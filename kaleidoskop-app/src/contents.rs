//! Inhalt der Objektkammer und Spiegelgeometrie: gemeinsam für die Grafik-App und die Terminal-Version.

use crate::physics::{Physics, STEP};
use crate::pieces::{kind_target, plan_fill, spawn_one, Kind, Library, Rng};
use crate::settings::{Mirror, Settings};

pub struct Contents {
    pub lib: Library,
    pub phys: Physics,
    pub rng: Rng,
    pub acc: f32,
    pub time: f32,
}

pub fn lerp_tf(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

pub fn unwrap(prev: f32, cur: f32) -> f32 {
    let mut d = cur - prev;
    while d > std::f32::consts::PI {
        d -= std::f32::consts::TAU;
    }
    while d < -std::f32::consts::PI {
        d += std::f32::consts::TAU;
    }
    prev + d
}

pub struct MirrorGeom {
    pub lines: [[f32; 4]; 4],
    pub n: u32,
    pub limit: f32,
    pub span: f32,
    /// Umschließendes Rechteck der Grundfläche (mit Rand für die Mipmap-Stufen)
    pub rect: [f32; 4],
    /// Gitter, auf dem sich das Muster wiederholt (nur bei 3 und 4 Spiegeln): zwei kürzeste Verschiebungen b1, b2,
    /// dazu die Umkehrmatrix (Zeilen) und der Abstand, ab dem ein Punkt erst ins Gitter zurückgeholt wird (0 = nie)
    pub lattice: [f32; 4],
    pub lattice_inv: [f32; 4],
    pub reduce_r: f32,
}

impl MirrorGeom {
    /// Punkt um ganze Gitterabstände zur Mitte zurückholen, statt ihn Dutzende Male zu spiegeln.
    /// Das ändert das Bild nicht (das Muster wiederholt sich genau so), kostet aber nur einen Schritt:
    /// weit herausgezoomt wurde jeder Bildpunkt sonst so oft gespiegelt, dass Handy-GPUs ins Stocken kamen.
    /// Gibt den Punkt und die abgezogene Verschiebung zurück.
    #[allow(dead_code)] // genutzt vom Terminal und in Tests; die Grafik-App macht dasselbe im Shader
    pub fn reduce(&self, p: [f32; 2]) -> ([f32; 2], [f32; 2]) {
        if self.reduce_r <= 0.0 || p[0] * p[0] + p[1] * p[1] < self.reduce_r * self.reduce_r {
            return (p, [0.0, 0.0]);
        }
        let (b, i) = (self.lattice, self.lattice_inv);
        let u = (i[0] * p[0] + i[1] * p[1]).round();
        let v = (i[2] * p[0] + i[3] * p[1]).round();
        let l = [u * b[0] + v * b[2], u * b[1] + v * b[3]];
        ([p[0] - l[0], p[1] - l[1]], l)
    }
}

/// Die zwei kürzesten reinen Verschiebungen, die die Spiegel erzeugen: alle Folgen von bis zu 8 Spiegelungen
/// durchprobieren und die behalten, die nichts drehen oder spiegeln
fn find_lattice(lines: &[[f32; 4]]) -> Option<([f32; 2], [f32; 2])> {
    // Abbildung p ↦ M·p + t als (M zeilenweise, t)
    let mut layer: Vec<([f32; 4], [f32; 2])> = vec![([1.0, 0.0, 0.0, 1.0], [0.0, 0.0])];
    let mut found: Vec<[f32; 2]> = Vec::new();
    for _ in 0..8 {
        let mut next = Vec::new();
        for (m, t) in &layer {
            for l in lines {
                let (nx, ny, d) = (l[0], l[1], l[2]);
                let r = [1.0 - 2.0 * nx * nx, -2.0 * nx * ny, -2.0 * nx * ny, 1.0 - 2.0 * ny * ny];
                let m2 = [r[0] * m[0] + r[1] * m[2], r[0] * m[1] + r[1] * m[3], r[2] * m[0] + r[3] * m[2], r[2] * m[1] + r[3] * m[3]];
                let t2 = [r[0] * t[0] + r[1] * t[1] + 2.0 * d * nx, r[2] * t[0] + r[3] * t[1] + 2.0 * d * ny];
                let ident = (m2[0] - 1.0).abs() < 1e-4 && m2[1].abs() < 1e-4 && m2[2].abs() < 1e-4 && (m2[3] - 1.0).abs() < 1e-4;
                if ident && t2[0].hypot(t2[1]) > 1e-3 {
                    found.push(t2);
                }
                next.push((m2, t2));
            }
        }
        layer = next;
    }
    found.sort_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])));
    let b1 = *found.first()?;
    let b2 = *found.iter().find(|b| (b1[0] * b[1] - b1[1] * b[0]).abs() > 1e-3 * b1[0].hypot(b1[1]) * b[0].hypot(b[1]))?;
    Some((b1, b2))
}

fn bounds(pts: &[[f32; 2]]) -> [f32; 4] {
    let m = 0.05;
    let mut r = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for p in pts {
        r = [r[0].min(p[0]), r[1].min(p[1]), r[2].max(p[0]), r[3].max(p[1])];
    }
    [r[0] - m, r[1] - m, r[2] + m, r[3] + m]
}

pub fn mirror_geom(m: Mirror) -> MirrorGeom {
    let c30 = (std::f32::consts::PI / 6.0).cos();
    let poly: Option<Vec<[f32; 2]>> = match m {
        Mirror::Tri60 => Some(vec![[0.0, 1.0], [-c30, -0.5], [c30, -0.5]]),
        Mirror::Tri45 => Some(vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]),
        Mirror::Tri30 => Some(vec![[0.0, 0.0], [1.0, 0.0], [0.0, 3f32.sqrt()]]),
        Mirror::Square => Some(vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]),
        _ => None,
    };
    let mut lines = [[0.0f32; 4]; 4];
    if let Some(poly) = poly {
        let k = poly.len();
        let cx = poly.iter().map(|p| p[0]).sum::<f32>() / k as f32;
        let cy = poly.iter().map(|p| p[1]).sum::<f32>() / k as f32;
        let v: Vec<[f32; 2]> = poly.iter().map(|p| [p[0] - cx, p[1] - cy]).collect();
        let far = v.iter().map(|p| (p[0] * p[0] + p[1] * p[1]).sqrt()).fold(0.0, f32::max);
        // Wie im echten Kaleidoskop reichen die Spiegelecken fast bis an die Rohrwand
        let v: Vec<[f32; 2]> = v.iter().map(|p| [p[0] / far * 0.86, p[1] / far * 0.86]).collect();
        let mut span = 0.0f32;
        for i in 0..k {
            let (a, b) = (v[i], v[(i + 1) % k]);
            let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
            let len = (ex * ex + ey * ey).sqrt();
            span = span.max(len);
            let (mut nx, mut ny) = (-ey / len, ex / len);
            if nx * -a[0] + ny * -a[1] < 0.0 {
                nx = -nx;
                ny = -ny;
            }
            lines[i] = [nx, ny, nx * a[0] + ny * a[1], 0.0];
        }
        let (lattice, lattice_inv, reduce_r) = match find_lattice(&lines[..k]) {
            Some((b1, b2)) => {
                let det = b1[0] * b2[1] - b2[0] * b1[1];
                // Erst weiter draußen zurückholen: dort hätte das Bild ohnehin 12 und mehr Spiegelungen
                ([b1[0], b1[1], b2[0], b2[1]], [b2[1] / det, -b2[0] / det, -b1[1] / det, b1[0] / det], 6.0 * span)
            }
            None => ([0.0; 4], [0.0; 4], 0.0),
        };
        MirrorGeom { lines, n: k as u32, limit: 0.0, span, rect: bounds(&v), lattice, lattice_inv, reduce_r }
    } else {
        let th = match m {
            Mirror::W60 => std::f32::consts::PI / 3.0,
            Mirror::W45 => std::f32::consts::PI / 4.0,
            Mirror::W36 => std::f32::consts::PI / 5.0,
            _ => std::f32::consts::PI / 6.0,
        };
        // Der Spiegelkeil zeigt nach unten, dorthin, wo die Teile liegen
        let half = -std::f32::consts::FRAC_PI_2;
        for (i, phi) in [half - th / 2.0, half + th / 2.0].iter().enumerate() {
            let (dx, dy) = (phi.cos(), phi.sin());
            let (mut nx, mut ny) = (-dy, dx);
            if ny > 0.0 {
                nx = -nx;
                ny = -ny;
            }
            lines[i] = [nx, ny, 0.0, 0.0];
        }
        let lim = 0.9;
        let (a1, a2) = (half - th / 2.0, half + th / 2.0);
        let pts = [[0.0, 0.0], [a1.cos() * lim, a1.sin() * lim], [a2.cos() * lim, a2.sin() * lim], [0.0, -lim]];
        MirrorGeom { lines, n: 2, limit: lim, span: 0.0, rect: bounds(&pts), lattice: [0.0; 4], lattice_inv: [0.0; 4], reduce_r: 0.0 }
    }
}

impl Contents {
    pub fn new(settings: &Settings, seed: u64, lib: Library) -> Contents {
        let mut c = Contents { lib, phys: Physics::new(), rng: Rng::new(seed ^ 0xA5A5), acc: 0.0, time: 0.0 };
        c.phys.set_mode(settings.chamber, settings.liveliness);
        c.refill(settings);
        c
    }

    /// Anteil des laufenden Physikschritts, für Zwischenbilder
    pub fn alpha(&self) -> f32 {
        (self.acc / STEP).clamp(0.0, 1.0)
    }

    /// Kammerwinkel im aktuellen Zwischenbild
    pub fn angle(&self) -> f32 {
        let a = unwrap(self.phys.angle_prev, self.phys.angle);
        self.phys.angle_prev + (a - self.phys.angle_prev) * self.alpha()
    }

    pub fn refill(&mut self, s: &Settings) {
        let spawns = plan_fill(&self.lib, s.fill, &s.kinds, &mut self.rng);
        self.phys.fill(&self.lib, spawns, &mut self.rng);
        self.acc = 0.0;
    }

    /// Füllmenge und Teilearten live angleichen: je Bild höchstens ein Teil pro Art dazu oder weg.
    /// Neue Teile fallen von oben hinein; entfernt wird das tiefste Teil, das meist außerhalb
    /// des Spiegelbilds liegt.
    fn sync(&mut self, s: &Settings, last_tf: &mut Vec<[f32; 3]>) {
        for kind in Kind::ALL {
            let target = kind_target(&self.lib, s.fill, &s.kinds, kind);
            let area: f32 = self.phys.pieces.iter().filter(|p| p.kind == kind).map(|p| p.area).sum();
            if area < target {
                let Some(sp) = spawn_one(&self.lib, kind, &mut self.rng) else { continue };
                let a = self.lib.variants[sp.variant].area * sp.ext * sp.ext;
                if area + a * 0.5 < target {
                    self.phys.drop_in(&self.lib, &sp, &mut self.rng);
                    if let Some(p) = self.phys.pieces.last() {
                        if last_tf.len() + 1 == self.phys.pieces.len() {
                            last_tf.push(p.cur);
                        }
                    }
                }
            } else if let Some(idx) = self
                .phys
                .pieces
                .iter()
                .enumerate()
                .filter(|(_, p)| p.kind == kind)
                .min_by(|a, b| a.1.cur[1].total_cmp(&b.1.cur[1]))
                .map(|(i, _)| i)
            {
                if area - self.phys.pieces[idx].area * 0.5 > target {
                    self.phys.remove(idx);
                    if idx < last_tf.len() {
                        last_tf.remove(idx);
                    }
                }
            }
        }
    }

    /// Simuliert `dt` Sekunden in festen Schritten; die Drehung bleibt dadurch gleichmäßig
    /// `last_tf` (Lage je Teil im letzten Bild) wird beim Hinzufügen und Entfernen mitgeführt
    pub fn advance(&mut self, s: &Settings, dt: f32, last_tf: &mut Vec<[f32; 3]>) {
        self.phys.set_mode(s.chamber, s.liveliness);
        self.sync(s, last_tf);
        self.time += dt;
        self.acc += dt.min(0.25);
        let mut n = 0;
        while self.acc >= STEP && n < 60 {
            self.phys.step();
            self.acc -= STEP;
            n += 1;
        }
        if n == 60 {
            self.acc = 0.0;
        }
    }

}

#[cfg(test)]
mod escape_test {
    use super::*;
    use crate::physics::RW;

    fn outside(c: &Contents) -> usize {
        c.phys.pieces.iter().filter(|p| (p.cur[0].powi(2) + p.cur[1].powi(2)).sqrt() > RW + 0.15).count()
    }

    #[test]
    fn pieces_stay_inside() {
        let s = Settings::default();
        let all = [("ruhig", false, 0.0, 0.6), ("neigen", true, 0.0, 0.6), ("schütteln", false, 0.3, 0.6), ("party", true, 0.25, 3.0), ("rucken", false, -0.15, 0.6)];
        let pick = std::env::var("KAL_ESC").ok();
        for (name, tilt, shake, omega) in all.into_iter().filter(|c| pick.as_deref().is_none_or(|p| p == c.0)) {
            let mut c = Contents::new(&s, 7, Library::load(&crate::pieces::asset_dir().unwrap()).unwrap());
            let n0 = c.phys.pieces.len();
            let mut tf = Vec::new();
            let dt = 1.0 / 60.0;
            for f in 0..(120.0 / dt) as usize {
                let t = f as f32 * dt;
                c.phys.omega = omega;
                if tilt {
                    // Handy dreht sich langsam in der Hand: Schwerkraft wandert rundherum
                    let a = t * 0.7;
                    c.phys.set_gravity([9.0 * a.cos(), 9.0 * a.sin()]);
                }
                if shake < 0.0 && f % (-shake / dt).max(1.0) as usize == 0 {
                    // kräftige Rucke in wechselnde Richtungen
                    let a = t * 2.3;
                    c.phys.jolt([4.0 * a.cos(), 4.0 * a.sin()], &mut c.rng);
                }
                if shake > 0.0 && f % (shake / dt).max(1.0) as usize == 0 {
                    c.phys.shake(&mut c.rng);
                }
                c.advance(&s, dt, &mut tf);
            }
            eprintln!("{name}: {n0} Teile -> {} Teile, davon {} außerhalb, {} stecken in der Wand", c.phys.pieces.len(), outside(&c), c.phys.stuck(0.03));
        }
    }
}

#[cfg(test)]
mod lattice_test {
    use super::*;

    /// Schritt für Schritt in die Grundfläche spiegeln (wie im Shader); gibt Punkt und Anzahl Spiegelungen zurück
    fn fold_slow(g: &MirrorGeom, p0: [f32; 2]) -> ([f32; 2], usize) {
        let mut p = p0;
        let mut k = 0;
        for _ in 0..2000 {
            let mut hit = false;
            for l in &g.lines[..g.n as usize] {
                let d = l[0] * p[0] + l[1] * p[1] - l[2];
                if d < 0.0 {
                    p = [p[0] - 2.0 * d * l[0], p[1] - 2.0 * d * l[1]];
                    k += 1;
                    hit = true;
                }
            }
            if !hit {
                break;
            }
        }
        (p, k)
    }

    /// Zurückholen ins Gitter ändert das Bild nicht: Jeder weit entfernte Punkt landet in der Grundfläche
    /// genau dort, wo er auch durch schrittweises Spiegeln landet – mit viel weniger Spiegelungen
    #[test]
    fn lattice_shortcut_matches_folding() {
        for m in [Mirror::Tri60, Mirror::Tri45, Mirror::Tri30, Mirror::Square] {
            let g = mirror_geom(m);
            assert!(g.reduce_r > 0.0, "{m:?}: kein Gitter gefunden");
            let (mut worst, mut slow_max, mut fast_max) = (0.0f32, 0, 0);
            for i in 0..4000 {
                let a = i as f32 * 2.399;
                let r = 2.0 + (i % 97) as f32 * 0.6;
                let p0 = [a.cos() * r, a.sin() * r];
                let (ps, ks) = fold_slow(&g, p0);
                let (pr, _) = g.reduce(p0);
                let (pf, kf) = fold_slow(&g, pr);
                worst = worst.max((ps[0] - pf[0]).hypot(ps[1] - pf[1]));
                slow_max = slow_max.max(ks);
                fast_max = fast_max.max(kf);
            }
            eprintln!("{m:?}: größte Abweichung {worst:.5}, Spiegelungen höchstens {slow_max} → {fast_max}");
            assert!(worst < 2e-3);
        }
    }
}
