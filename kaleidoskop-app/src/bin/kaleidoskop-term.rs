//! Kaleidoskop im Terminal: Block-Zeichen in 24-Bit-Farbe. Im Feinraster zeigt jedes Zeichen 2 × 3 Bildpunkte
//! (Sechstel-Blöcke mit zwei Farben, wie bei Bildbetrachtern für das Terminal), sonst 1 × 2 (Halbblöcke).
//! Dazu Nachleuchten, Musik mit Spektrum-Leiste und ein angedeuteter 3D-Tunnel.
//!
//! Physik, Spiegel und Blender-Glasteile stammen aus der Grafik-App; gerechnet wird auf dem Prozessor.
//! Pro Bild gehen nur geänderte Zellen ans Terminal, gebündelt als „Synchronized Output“, damit nichts flackert.

#![allow(dead_code)]

#[path = "../audio.rs"]
mod audio;
#[path = "../contents.rs"]
mod contents;
#[path = "../eqbars.rs"]
mod eqbars;
#[path = "../physics.rs"]
mod physics;
#[path = "../pieces.rs"]
mod pieces;
#[path = "../settings.rs"]
mod settings;

use std::io::Write;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind};
use crossterm::{cursor, execute, terminal};

use audio::{Audio, Levels, SPEC};
use contents::{lerp_tf, mirror_geom, unwrap, Contents, MirrorGeom};
use pieces::Library;
use eqbars::Bars;
use settings::{Chamber, EqStyle, Mirror, Settings};

const SETTINGS_FILE: &str = "settings-term.json";
const MAP: usize = 64;
const RW: f32 = 0.97;

// ---------- Glasteile als kleine Karten für den Prozessor ----------

fn f16_to_f32(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let e = ((h >> 10) & 0x1f) as i32;
    let m = (h & 0x3ff) as f32;
    match e {
        0 => sign * m * 2f32.powi(-24),
        31 => sign * 65504.0,
        _ => sign * (1.0 + m / 1024.0) * 2f32.powi(e - 15),
    }
}

/// Je Teil 64 × 64 Texel: Licht rgb + Deckung, Ablenkung xy + Dicke, Neigung xy
struct Maps {
    a: Vec<[f32; 4]>,
    b: Vec<[f32; 3]>,
    n: Vec<[f32; 2]>,
}

impl Maps {
    fn build(lib: &Library) -> Maps {
        let src = lib.size as usize;
        let f = (src / MAP).max(1);
        let per = src * src;
        let mut m = Maps { a: Vec::new(), b: Vec::new(), n: Vec::new() };
        for v in 0..lib.variants.len() {
            for y in 0..MAP {
                for x in 0..MAP {
                    let (mut a, mut b, mut n) = ([0.0f32; 4], [0.0f32; 3], [0.0f32; 2]);
                    for dy in 0..f {
                        for dx in 0..f {
                            let i = v * per + (y * f + dy) * src + (x * f + dx);
                            for k in 0..4 {
                                a[k] += f16_to_f32(u16::from_le_bytes([lib.maps_a[i * 8 + k * 2], lib.maps_a[i * 8 + k * 2 + 1]]));
                            }
                            for k in 0..3 {
                                b[k] += f16_to_f32(u16::from_le_bytes([lib.maps_b[i * 8 + k * 2], lib.maps_b[i * 8 + k * 2 + 1]]));
                            }
                            n[0] += lib.maps_c[i * 2] as f32 / 127.5 - 1.0;
                            n[1] += lib.maps_c[i * 2 + 1] as f32 / 127.5 - 1.0;
                        }
                    }
                    let w = 1.0 / (f * f) as f32;
                    m.a.push(a.map(|x| x * w));
                    m.b.push(b.map(|x| x * w));
                    m.n.push(n.map(|x| x * w));
                }
            }
        }
        m
    }

    /// Bilinear abtasten; uv in [0, 1], Zeile 0 oben
    fn sample(&self, layer: usize, u: f32, v: f32) -> ([f32; 4], [f32; 3], [f32; 2]) {
        let x = (u * MAP as f32 - 0.5).clamp(0.0, (MAP - 1) as f32);
        let y = (v * MAP as f32 - 0.5).clamp(0.0, (MAP - 1) as f32);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(MAP - 1), (y0 + 1).min(MAP - 1));
        let (tx, ty) = (x - x0 as f32, y - y0 as f32);
        let base = layer * MAP * MAP;
        let idx = [base + y0 * MAP + x0, base + y0 * MAP + x1, base + y1 * MAP + x0, base + y1 * MAP + x1];
        let wts = [(1.0 - tx) * (1.0 - ty), tx * (1.0 - ty), (1.0 - tx) * ty, tx * ty];
        let (mut a, mut b, mut n) = ([0.0f32; 4], [0.0f32; 3], [0.0f32; 2]);
        for (i, w) in idx.iter().zip(wts) {
            for k in 0..4 {
                a[k] += self.a[*i][k] * w;
            }
            for k in 0..3 {
                b[k] += self.b[*i][k] * w;
            }
            for k in 0..2 {
                n[k] += self.n[*i][k] * w;
            }
        }
        (a, b, n)
    }
}

// ---------- Kammer auf dem Prozessor zeichnen ----------

/// Bild der Objektkammer, deckt [-1, 1]² ab (y nach oben)
struct Cell {
    res: usize,
    px: Vec<[f32; 3]>,
    under: Vec<[f32; 3]>,
}

impl Cell {
    fn new() -> Cell {
        Cell { res: 0, px: Vec::new(), under: Vec::new() }
    }

    fn resize(&mut self, res: usize) {
        if res != self.res {
            self.res = res;
            self.px = vec![[0.0; 3]; res * res];
            self.under = vec![[0.0; 3]; res * res];
        }
    }

    fn to_px(&self, p: [f32; 2]) -> (f32, f32) {
        ((p[0] * 0.5 + 0.5) * self.res as f32 - 0.5, (0.5 - p[1] * 0.5) * self.res as f32 - 0.5)
    }

    fn to_cell(&self, x: usize, y: usize) -> [f32; 2] {
        let r = self.res as f32;
        [(x as f32 + 0.5) / r * 2.0 - 1.0, 1.0 - (y as f32 + 0.5) / r * 2.0]
    }

    fn sample(buf: &[[f32; 3]], res: usize, p: [f32; 2]) -> [f32; 3] {
        let x = ((p[0] * 0.5 + 0.5) * res as f32 - 0.5).clamp(0.0, (res - 1) as f32);
        let y = ((0.5 - p[1] * 0.5) * res as f32 - 0.5).clamp(0.0, (res - 1) as f32);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(res - 1), (y0 + 1).min(res - 1));
        let (tx, ty) = (x - x0 as f32, y - y0 as f32);
        let mut c = [0.0; 3];
        for k in 0..3 {
            let a = buf[y0 * res + x0][k] * (1.0 - tx) + buf[y0 * res + x1][k] * tx;
            let b = buf[y1 * res + x0][k] * (1.0 - tx) + buf[y1 * res + x1][k] * tx;
            c[k] = a * (1.0 - ty) + b * ty;
        }
        c
    }
}

struct Light {
    col: [f32; 3],
    hot: f32,
}

fn backlight(p: [f32; 2], l: &Light) -> [f32; 3] {
    let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
    if r > RW {
        return [0.0; 3];
    }
    let (dx, dy) = (p[0] - 0.16, p[1] - 0.24);
    let hot = l.hot * (-(dx * dx + dy * dy) / (2.0 * 0.34 * 0.34)).exp();
    let k = 1.25 * (0.8 + 0.2 * (1.0 - r * r)) * (1.0 + hot);
    l.col.map(|c| c * k)
}

const GLINT_LIGHTS: [[f32; 3]; 4] = [[0.78, 0.45, 0.42], [-0.58, 0.49, 0.64], [-0.32, -0.49, 0.81], [0.47, -0.67, 0.57]];

/// Kammer zeichnen: Licht, farbige Teile (filtern), Lupen-Teile (brechen das Bild darunter), Glanzlichter
fn draw_cell(cell: &mut Cell, c: &Contents, maps: &Maps, rect: [f32; 4], light: &Light, tfs: &[[f32; 3]]) {
    let res = cell.res;
    let (x0f, y0f) = cell.to_px([rect[0], rect[3]]);
    let (x1f, y1f) = cell.to_px([rect[2], rect[1]]);
    let bx0 = (x0f.floor().max(0.0)) as usize;
    let by0 = (y0f.floor().max(0.0)) as usize;
    let bx1 = (x1f.ceil() as usize + 1).min(res);
    let by1 = (y1f.ceil() as usize + 1).min(res);
    for y in by0..by1 {
        for x in bx0..bx1 {
            cell.px[y * res + x] = backlight(cell.to_cell(x, y), light);
        }
    }
    let hv: Vec<[f32; 3]> = GLINT_LIGHTS
        .iter()
        .map(|l| {
            let n = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
            let h = [l[0] / n, l[1] / n, l[2] / n + 1.0];
            let hn = (h[0] * h[0] + h[1] * h[1] + h[2] * h[2]).sqrt();
            h.map(|v| v / hn)
        })
        .collect();

    for pass in 0..2 {
        if pass == 1 {
            for y in by0..by1 {
                let row = y * res;
                cell.under[row + bx0..row + bx1].copy_from_slice(&cell.px[row + bx0..row + bx1]);
            }
        }
        for (p, tf) in c.phys.pieces.iter().zip(tfs) {
            if p.top != (pass == 1) {
                continue;
            }
            let (cs, sn) = (tf[2].cos(), tf[2].sin());
            let reach = p.ext * (1.0 + p.half_h * p.half_h).sqrt();
            let (cx0, cy0) = cell.to_px([tf[0] - reach, tf[1] + reach]);
            let (cx1, cy1) = cell.to_px([tf[0] + reach, tf[1] - reach]);
            let xa = (cx0.floor().max(bx0 as f32)) as usize;
            let ya = (cy0.floor().max(by0 as f32)) as usize;
            let xb = (cx1.ceil() as usize + 1).min(bx1);
            let yb = (cy1.ceil() as usize + 1).min(by1);
            let m = &p.mat;
            for y in ya..yb {
                for x in xa..xb {
                    let w = cell.to_cell(x, y);
                    let (dx, dy) = ((w[0] - tf[0]) / p.ext, (w[1] - tf[1]) / p.ext);
                    let q = [cs * dx + sn * dy, -sn * dx + cs * dy];
                    if q[0].abs() > 1.0 || q[1].abs() > p.half_h {
                        continue;
                    }
                    let (a, b, nl) = maps.sample(p.layer as usize, q[0] * 0.5 + 0.5, 0.5 - q[1] * 0.5);
                    let cov = a[3];
                    if cov < 0.003 {
                        continue;
                    }
                    // Farbe nach Dicke; dichroitisches Glas wechselt den Ton mit Neigung und Drehung
                    let mut sigma = m.sigma;
                    if m.dichroic > 0.0 {
                        let ph = (nl[0] * 0.6 + nl[1] * 0.8) * 9.0 + b[2] * 4.0 + tf[2] * 1.5;
                        let k = m.dichroic * (0.5 + 0.5 * ph.sin());
                        for i in 0..3 {
                            sigma[i] += (m.sigma2[i] - sigma[i]) * k;
                        }
                    }
                    let t = [0, 1, 2].map(|i| a[i] * (-sigma[i] * b[2]).exp());
                    let idx = y * res + x;
                    if pass == 0 {
                        for i in 0..3 {
                            cell.px[idx][i] *= 1.0 + (t[i] - 1.0) * cov;
                        }
                    } else {
                        let off = [(cs * b[0] - sn * b[1]) * p.ext, (sn * b[0] + cs * b[1]) * p.ext];
                        let seen = Cell::sample(&cell.under, res, [w[0] + off[0], w[1] + off[1]]);
                        let base = cell.under[idx];
                        for i in 0..3 {
                            cell.px[idx][i] += (t[i] * seen[i] - base[i]) * cov;
                        }
                    }
                    if m.glint >= 0.5 {
                        let n2 = [cs * nl[0] - sn * nl[1], sn * nl[0] + cs * nl[1]];
                        let nz = (1.0 - n2[0] * n2[0] - n2[1] * n2[1]).max(0.0).sqrt();
                        let spec: f32 = hv.iter().map(|h| (n2[0] * h[0] + n2[1] * h[1] + nz * h[2]).max(0.0).powf(220.0)).sum();
                        if spec > 1e-3 {
                            for i in 0..3 {
                                let tint = 1.0 + ((-m.sigma[i] * 0.3).exp() - 1.0) * 0.6;
                                cell.px[idx][i] += tint * spec * m.glint * 2.5 * cov;
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Schwarzer Hintergrund: Das Licht hinter den Gläsern fällt weg, nur ihre Farbe leuchtet.
/// Zuerst die Lichtfarbe herausrechnen (sonst bliebe warmes Licht bräunlich stehen); was dann alle
/// drei Farbanteile gemeinsam haben, ist Weiß: das wird abgezogen und der Rest verstärkt.
fn without_white(c: [f32; 3], light: [f32; 3], gain: f32) -> [f32; 3] {
    let n = [0, 1, 2].map(|i| c[i] / light[i].max(0.05));
    let white = n[0].min(n[1]).min(n[2]);
    n.map(|v| (v - 0.98 * white) * gain)
}

/// OLED-Modus: schwarzer Hintergrund, dazu Schwarz-Stufe und Farbkraft (0..1) wie beim Color-Boost der Desktop-App
#[derive(Clone, Copy)]
struct Oled {
    black: f32,
    vivid: f32,
}

fn oled_of(s: &Settings) -> Option<Oled> {
    s.term_oled.then_some(Oled { black: s.oled_black, vivid: s.oled_vivid })
}

/// Khronos PBR Neutral, wie in der Grafik-App: Farben bleiben bis kurz vor Weiß satt.
/// Ergebnis in Bildschirmwerten 0..1 (mit Gamma), noch ohne Rundung auf 8 Bit.
/// Im OLED-Modus vorher Lebendigkeit (blasse Farben gewinnen viel, satte wenig), danach Schwarzwert und Kontrast.
fn tone(c_in: [f32; 3], oled: Option<Oled>) -> [f32; 3] {
    let mut c0 = c_in;
    if let Some(o) = oled {
        let l = 0.2126 * c0[0] + 0.7152 * c0[1] + 0.0722 * c0[2];
        let hi = c0[0].max(c0[1]).max(c0[2]);
        let sat = (hi - c0[0].min(c0[1]).min(c0[2])) / hi.max(1e-4);
        let k = 1.0 + o.vivid * (0.5 + 1.6 * (1.0 - sat));
        c0 = c0.map(|v| (l + (v - l) * k).max(0.0));
    }
    let (start, desat) = (0.76f32, 0.15f32);
    let x = c0[0].min(c0[1]).min(c0[2]);
    let offset = if x < 0.08 { x - 6.25 * x * x } else { 0.04 };
    let mut c = c0.map(|v| v - offset);
    let peak = c[0].max(c[1]).max(c[2]);
    if peak >= start {
        let d = 1.0 - start;
        let np = 1.0 - d * d / (peak + d - start);
        c = c.map(|v| v * np / peak);
        let g = 1.0 - 1.0 / (desat * (peak - np) + 1.0);
        c = c.map(|v| v + (np - v) * g);
    }
    let Some(o) = oled else {
        return c.map(|v| v.clamp(0.0, 1.0).powf(1.0 / 2.2));
    };
    // Schwarzwert: schwache Schleier und dunkles Glimmen werden echtes Schwarz; S-Kurve für knackigen Kontrast
    let b = 0.035 * o.black;
    c.map(|v| {
        let d = ((v - b).max(0.0) / (1.0 - b)).clamp(0.0, 1.0).powf(1.0 / 2.2);
        d + (d * d * (3.0 - 2.0 * d) - d) * 0.375
    })
}

/// Punkt in die Grundfläche zurückfalten: Ergebnis, Anzahl Spiegelungen, Abstand zur nächsten Spiegelkante
fn fold(g: &MirrorGeom, p0: [f32; 2]) -> ([f32; 2], i32, f32) {
    let n = g.n as usize;
    // Weit draußen erst um ganze Gitterabstände zurückholen (ändert das Muster nicht, spart viele Spiegelungen)
    let (mut p, shift) = g.reduce(p0);
    let mut k = if shift != [0.0, 0.0] { 12 } else { 0 };
    for _ in 0..160 {
        let mut hit = false;
        for l in &g.lines[..n] {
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
    let e = g.lines[..n].iter().map(|l| l[0] * p[0] + l[1] * p[1] - l[2]).fold(1e3f32, f32::min);
    (p, k, e)
}

/// Abtastpunkte je Bildpunkt: 4 für glatte Kanten, im ruhigen Modus einer (spart Rechenzeit)
const SUB4: [[f32; 2]; 4] = [[0.125, 0.375], [-0.375, 0.125], [0.375, -0.125], [-0.125, -0.375]];
const SUB1: [[f32; 2]; 1] = [[0.0, 0.0]];

/// Lage der Bildpunkte: `w` × `h` Punkte, ein Punkt ist `aspect`-mal so hoch wie breit
struct Grid {
    w: usize,
    h: usize,
    aspect: f32,
}

impl Grid {
    fn min_dim(&self) -> f32 {
        (self.w as f32).min(self.h as f32 * self.aspect)
    }
    /// Bildpunkt (mit Versatz) relativ zur Bildmitte, in Punktbreiten, y nach oben
    fn centered(&self, px: usize, py: usize, o: [f32; 2]) -> [f32; 2] {
        [px as f32 + 0.5 + o[0] - self.w as f32 * 0.5, (self.h as f32 * 0.5 - (py as f32 + 0.5 + o[1])) * self.aspect]
    }
}

/// Jeden Bildpunkt berechnen, die Zeilen auf mehrere Prozessorkerne verteilt
fn par_pixels(img: &mut [[f32; 3]], w: usize, f: impl Fn(usize, usize) -> [f32; 3] + Sync) {
    let h = img.len() / w.max(1);
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 8);
    let rows = h.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (i, chunk) in img.chunks_mut(rows * w).enumerate() {
            let f = &f;
            sc.spawn(move || {
                for (j, px) in chunk.iter_mut().enumerate() {
                    *px = f(j % w, i * rows + j / w);
                }
            });
        }
    });
}

/// Lichtverlust je Spiegelung (ein Hauch Grün bei schwächeren Spiegeln)
fn mirror_att(s: &Settings) -> [f32; 3] {
    let r = s.reflectance;
    let tint = ((0.95 - r) / 0.13).clamp(0.0, 1.0);
    [r * (1.0 - 0.025 * tint), r, r * (1.0 - 0.015 * tint)]
}

/// Spiegeln: jeden Bildpunkt in die Grundfläche zurückfalten
fn mirror(img: &mut [[f32; 3]], gr: &Grid, cell: &Cell, s: &Settings, light: [f32; 3], expo: f32, sub: &[[f32; 2]]) {
    let g = mirror_geom(s.mirror);
    let min_dim = gr.min_dim();
    let scale = if g.limit > 0.0 { (0.47 * min_dim / g.limit) * (s.size / 0.5) } else { s.size * min_dim / g.span };
    let att = mirror_att(s);
    let eye = if s.eyepiece { 0.47 * min_dim } else { 0.0 };
    let wsub = 1.0 / sub.len() as f32;
    let oled = oled_of(s);
    par_pixels(img, gr.w, |px, py| {
            let mut acc = [0.0f32; 3];
            for &o in sub {
                let c = gr.centered(px, py, o);
                let p0 = [c[0] / scale, c[1] / scale];
                let (p, k, e) = fold(&g, p0);
                let mut col = Cell::sample(&cell.px, cell.res, p);
                if oled.is_some() {
                    col = without_white(col, light, 1.5);
                }
                // Lichtverlust je Spiegelung und feine Fugen an den Spiegelkanten
                let seam = 0.62 + 0.38 * (e * scale / 1.3).clamp(0.0, 1.0);
                // Lichtverlust nur bis 12 Spiegelungen: weit herausgezoomt bleibt das Muster bis an den Rand sichtbar
                for i in 0..3 {
                    col[i] *= att[i].powi(k.min(12)) * seam;
                }
                if g.limit > 0.0 {
                    let r0 = (p0[0] * p0[0] + p0[1] * p0[1]).sqrt();
                    let v = 1.0 - 0.38 * ((r0 - 0.86 * g.limit) / (0.14 * g.limit)).clamp(0.0, 1.0);
                    let cut = if r0 > g.limit { 0.0 } else { 1.0 };
                    col = col.map(|c| c * v * cut);
                }
                for i in 0..3 {
                    acc[i] += col[i] * wsub;
                }
            }
            if eye > 0.0 {
                let c = gr.centered(px, py, [0.0, 0.0]);
                let d = (c[0] * c[0] + c[1] * c[1]).sqrt();
                let v = (1.0 - 0.55 * ((d - 0.78 * eye) / (0.22 * eye)).clamp(0.0, 1.0)) * (eye + 0.5 - d).clamp(0.0, 1.0);
                acc = acc.map(|c| c * v);
            }
            tone(acc.map(|c| c * expo), oled)
    });
}

/// Dreieckswelle mit Periode 2 (0..1..0): an jeder Naht gespiegelt, darum ohne sichtbaren Sprung
fn tri(t: f32) -> f32 {
    (t.rem_euclid(2.0) - 1.0).abs()
}

/// Wie in der Grafik-App: Zwei-Spiegel-Keile ergeben keine Tunnelwand, dann das Dreieck
fn tunnel_mirror(m: Mirror) -> Mirror {
    if matches!(m, Mirror::Tri60 | Mirror::Tri45 | Mirror::Tri30 | Mirror::Square) { m } else { Mirror::Tri60 }
}

/// Angedeuteter 3D-Tunnel wie in alten Demos: Jeder Bildpunkt blickt auf eine Stelle der Rohrwand
/// (Winkel um die Achse, Tiefe ∝ 1/Abstand zur Mitte). Die Wand trägt das Kaleidoskop-Muster;
/// nach hinten verblasst sie ins Schwarze.
#[allow(clippy::too_many_arguments)]
fn tunnel(img: &mut [[f32; 3]], gr: &Grid, cell: &Cell, s: &Settings, light: [f32; 3], expo: f32, z: f32, sub: &[[f32; 2]]) {
    let g = mirror_geom(tunnel_mirror(s.mirror));
    let att = mirror_att(s);
    let r0 = 0.5 * gr.min_dim() * (s.size / 0.5).clamp(0.4, 2.5);
    let wsub = 1.0 / sub.len() as f32;
    // Größe eines Musterfelds auf der Wand
    let tile = 1.25 * g.span.max(0.5);
    let oled = oled_of(s);
    par_pixels(img, gr.w, |px, py| {
        let mut acc = [0.0f32; 3];
        let c0 = gr.centered(px, py, [0.0, 0.0]);
        let r = (c0[0] * c0[0] + c0[1] * c0[1]).sqrt() / r0;
        // Nebel: in der Tiefe wird es dunkel, vorne am Rand leuchtet die Wand voll
        let t = ((r - 0.12) / 0.8).clamp(0.0, 1.0);
        let fog = t * t * (3.0 - 2.0 * t);
        if fog > 0.002 {
            for &o in sub {
                let c = gr.centered(px, py, o);
                let rr = ((c[0] * c[0] + c[1] * c[1]).sqrt() / r0).max(0.02);
                let depth = 0.9 / rr + z;
                // zwölf gespiegelte Bahnen rund um das Rohr
                let around = c[1].atan2(c[0]) / std::f32::consts::TAU * 12.0;
                let p0 = [(tri(around) - 0.5) * tile, (tri(depth) - 0.5) * tile];
                let (p, k, e) = fold(&g, p0);
                let mut col = Cell::sample(&cell.px, cell.res, p);
                // Dunkler Tunnel: das weiße Hintergrundlicht fällt weg, die farbigen Gläser leuchten
                col = without_white(col, light, 1.15);
                let seam = 0.55 + 0.45 * (e * 30.0).clamp(0.0, 1.0);
                for i in 0..3 {
                    col[i] *= att[i].powi(k.min(6)) * seam;
                }
                for i in 0..3 {
                    acc[i] += col[i] * wsub;
                }
            }
        }
        tone(acc.map(|c| c * expo * fog), oled)
    });
}

// ---------- Zeichen wählen ----------

/// Ein Zeichen auf dem Schirm: Glyphe, Vorder- und Hintergrundfarbe
#[derive(Clone, Copy, PartialEq, Debug)]
struct Glyph {
    ch: char,
    fg: [u8; 3],
    bg: [u8; 3],
}

/// Sechstel-Block für ein Muster: Bit 0/1 oben links/rechts, 2/3 Mitte, 4/5 unten
fn sextant(m: u32) -> char {
    match m {
        0 => ' ',
        21 => '▌',
        42 => '▐',
        63 => '█',
        _ => char::from_u32(0x1FB00 + m - 1 - (m > 21) as u32 - (m > 42) as u32).unwrap_or('█'),
    }
}

/// 4 × 4 Bayer-Muster: verteilt die Rundung auf 8 Bit, damit weiche Verläufe keine Stufen zeigen
const BAYER: [f32; 16] = [0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0];

fn quant(c: [f32; 3], d: f32) -> [u8; 3] {
    c.map(|v| (v * 255.0 + d).clamp(0.0, 255.0) as u8)
}

fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

/// Für ein Zeichen Muster und zwei Farben wählen, die seine Bildpunkte am besten wiedergeben
fn fit_cell(img: &[[f32; 3]], cols: usize, sx: usize, sy: usize, row: usize, col: usize) -> Glyph {
    let w = cols * sx;
    let d = BAYER[(row & 3) * 4 + (col & 3)] / 16.0 - 0.47;
    let mut px = [[0.0f32; 3]; 6];
    for j in 0..sy {
        for i in 0..sx {
            px[j * sx + i] = img[(row * sy + j) * w + col * sx + i];
        }
    }
    if sx == 1 {
        let (t, b) = (px[0], px[1]);
        if dist2(t, b) < 0.0004 {
            let m = [0, 1, 2].map(|i| 0.5 * (t[i] + b[i]));
            Glyph { ch: ' ', fg: quant(m, d), bg: quant(m, d) }
        } else {
            Glyph { ch: '▀', fg: quant(t, d), bg: quant(b, d) }
        }
    } else {
        // Alle Aufteilungen der 6 Punkte in zwei Gruppen prüfen (die Hälfte genügt, der Rest ist vertauscht).
        // Fehler = Summe der Abweichungen vom Gruppenmittel; die Quadratsumme aller Punkte ist für alle gleich.
        let tot = px.iter().fold([0.0f32; 3], |a, p| [a[0] + p[0], a[1] + p[1], a[2] + p[2]]);
        let mut best = (0u32, -(tot[0] * tot[0] + tot[1] * tot[1] + tot[2] * tot[2]) / 6.0);
        for m in (2u32..64).step_by(2) {
            let mut s1 = [0.0f32; 3];
            let n1 = m.count_ones() as f32;
            for (k, p) in px.iter().enumerate() {
                if m >> k & 1 == 1 {
                    s1[0] += p[0];
                    s1[1] += p[1];
                    s1[2] += p[2];
                }
            }
            let s0 = [tot[0] - s1[0], tot[1] - s1[1], tot[2] - s1[2]];
            let e = -(s1[0] * s1[0] + s1[1] * s1[1] + s1[2] * s1[2]) / n1 - (s0[0] * s0[0] + s0[1] * s0[1] + s0[2] * s0[2]) / (6.0 - n1);
            if e < best.1 - 1e-6 {
                best = (m, e);
            }
        }
        let m = best.0;
        let n1 = m.count_ones() as f32;
        if m == 0 {
            let c = tot.map(|v| v / 6.0);
            Glyph { ch: ' ', fg: quant(c, d), bg: quant(c, d) }
        } else {
            let mut s1 = [0.0f32; 3];
            for (k, p) in px.iter().enumerate() {
                if m >> k & 1 == 1 {
                    for i in 0..3 {
                        s1[i] += p[i];
                    }
                }
            }
            let fg = s1.map(|v| v / n1);
            let bg = [0, 1, 2].map(|i| (tot[i] - s1[i]) / (6.0 - n1));
            if dist2(fg, bg) < 0.0004 {
                let c = tot.map(|v| v / 6.0);
                Glyph { ch: ' ', fg: quant(c, d), bg: quant(c, d) }
            } else if n1 > 3.0 {
                // Größere Gruppe als Hintergrund: oft dieselbe Farbe wie beim Nachbarn, spart Farbbefehle
                Glyph { ch: sextant(63 - m), fg: quant(bg, d), bg: quant(fg, d) }
            } else {
                Glyph { ch: sextant(m), fg: quant(fg, d), bg: quant(bg, d) }
            }
        }
    }
}

// ---------- Musik: Equalizer-Anzeige ----------

/// Höhe der Equalizer-Anzeige in Bildpunkten (gerade)
fn eq_px(h: usize, height: f32) -> usize {
    (((h as f32 * height.clamp(0.08, 0.6)) as usize) & !1).max(6).min(h)
}

/// Hi-Fi-Stile ins Bild malen, Bildpunkt für Bildpunkt: Balken aus feinen Leuchtstrichen (ein Bildpunkt hoch,
/// dazwischen eine dunkle Fuge), jeder mit eigener dunkler Kontur; „Hi-Fi blau“ dazu mit Punkteskala.
/// Im Feinraster ist ein Strich ein Drittel einer Textzeile hoch.
fn draw_eq_stripes(img: &mut [[f32; 3]], gr: &Grid, sx: usize, bars: &Bars, style: EqStyle, height: f32) {
    let (w, h) = (gr.w, gr.h);
    let hh = eq_px(h, height);
    let slot = 4 * sx;
    let n = bars.h.len();
    if n == 0 || w < slot {
        return;
    }
    let x0 = (w - (n * slot).min(w)) / 2;
    let mut put = |x: usize, k: usize, c: [f32; 3]| {
        if x < w && k < hh {
            img[(h - 1 - k) * w + x] = c;
        }
    };
    let xn = |i: usize| i as f32 / (n.max(2) - 1) as f32;
    // Skalenhöhe in Bildpunkten: so weit, wie die Balken zuletzt gekommen sind
    let ax = (hh as f32 * bars.axis()).max(2.0);
    for (i, (&bh, &bp)) in bars.h.iter().zip(&bars.peak).enumerate() {
        let xs = x0 + i * slot;
        // Feinraster: Kontur | 4 Leuchtspalten | Kontur | frei | Skala; Halbblöcke: 3 Leuchtspalten | Skala
        let (lit, edges, dot_x): (std::ops::Range<usize>, Vec<usize>, usize) =
            if sx >= 2 { (xs + 1..xs + 5, vec![xs, xs + 5], xs + 7) } else { (xs..xs + 3, Vec::new(), xs + 3) };
        // Ruhestellung: unten leuchtet immer ein Strich
        let top = (((bh * hh as f32) as usize) & !1).max(2);
        if top > 0 {
            for k in 0..=top.min(hh - 1) {
                let on = k < top && k % 2 == 0;
                let c = if on { eqbars::color(style, xn(i), k as f32 / ax, false) } else { eqbars::DARK };
                for x in lit.clone() {
                    put(x, k, c);
                }
                for &x in &edges {
                    put(x, k, eqbars::DARK);
                }
            }
        }
        // Spitze: ein einzelner hellerer Strich, rundum dunkel gefasst
        let pk = ((bp * hh as f32) as usize) & !1;
        if pk >= top + 2 && pk < hh {
            for k in pk - 1..=pk + 1 {
                let c = if k == pk { eqbars::color(style, xn(i), k as f32 / ax, true) } else { eqbars::DARK };
                for x in lit.clone() {
                    put(x, k, c);
                }
                for &x in &edges {
                    put(x, k, eqbars::DARK);
                }
            }
        }
        if style == EqStyle::Vfd {
            // Punkteskala neben dem Balken, jeder Punkt dunkel gefasst
            for j in 1..=eqbars::DOTS {
                let k = ((j as f32 * ax / eqbars::DOTS as f32) as usize).min(hh - 2) & !1;
                put(dot_x, k, eqbars::dot_color(k as f32 / ax));
                if k > 0 {
                    put(dot_x, k - 1, eqbars::DARK);
                }
                put(dot_x, k + 1, eqbars::DARK);
            }
        }
    }
}

/// Spiegel-Stil ins Bild malen: jeder Balken wächst von einer Mittellinie gleich weit nach oben und unten,
/// innen türkis, außen magenta, rechts dunkel abgesetzt; die Mittellinie glimmt auch in Pausen
fn draw_eq_mirror(img: &mut [[f32; 3]], gr: &Grid, sx: usize, bars: &Bars, height: f32) {
    let (w, h) = (gr.w, gr.h);
    let hh = eq_px(h, height);
    let half = hh / 2;
    let slot = 3 * sx;
    let n = bars.h.len();
    if n == 0 || w < slot || half < 3 {
        return;
    }
    let x0 = (w - (n * slot).min(w)) / 2;
    let row = |k: usize| (h - 1 - k) * w;
    // dünne Mittellinie über die ganze Breite
    for x in x0..(x0 + n * slot).min(w) {
        img[row(half) + x] = [0.05, 0.3, 0.35];
    }
    for (i, (&bh, &bp)) in bars.h.iter().zip(&bars.peak).enumerate() {
        let xs = x0 + i * slot;
        let e = ((bh * half as f32) as usize).max(1);
        // Leuchtfläche, eine dunkle Kante, dann frei (dort bleibt das Bild sichtbar)
        let lit = xs..(xs + slot - 2).min(w);
        let gap = xs + slot - 2;
        let lo = half.saturating_sub(e + 1);
        let hi = (half + e + 1).min(hh - 1);
        for k in lo..=hi {
            let d = k.abs_diff(half);
            let c = if d <= e { eqbars::color(EqStyle::Mirror, 0.0, d as f32 / (half as f32 * bars.axis()), false) } else { eqbars::DARK };
            for x in lit.clone() {
                img[row(k) + x] = c;
            }
            if gap < w {
                img[row(k) + gap] = eqbars::DARK;
            }
        }
        // Spitzen oben und unten
        let p = (bp * half as f32) as usize;
        if p > e + 1 && half + p < hh && p <= half {
            let c = eqbars::color(EqStyle::Mirror, 0.0, p as f32 / (half as f32 * bars.axis()), true);
            for x in lit.clone() {
                img[row(half + p) + x] = c;
                img[row(half - p) + x] = c;
            }
        }
    }
}

/// Lage und Größe zweier Instrumente nebeneinander am unteren Rand: linke Kanten, obere Kante, Breite, Höhe
/// (in Bildpunkten). Alle Kanten liegen auf Zeichengrenzen, sonst teilten sich Instrument und Kaleidoskop
/// ein Zeichen und das Bild schiene in der obersten und untersten Zeile durch. `ratio` = Höhe/Breite in echten Längen.
/// `small`: halb so groß in der rechten unteren Ecke
fn meter_layout(gr: &Grid, sx: usize, sy: usize, height: f32, ratio: f32, small: bool) -> ([usize; 2], usize, usize, usize) {
    let hh = eq_px(gr.h, height * if small { 0.5 } else { 1.0 }).max(4 * sy);
    let mut mw = ((hh as f32 * gr.aspect) / ratio) as usize;
    mw = mw.min(gr.w * 44 / 100).max(8 * sx);
    mw -= mw % sx;
    let mut mh = ((mw as f32 * ratio / gr.aspect) as usize).min(gr.h);
    mh -= mh % sy;
    let gap = ((mw / 12).max(2 * sx) / sx) * sx;
    let mut left = if small { gr.w.saturating_sub(2 * mw + gap + 2 * sx) } else { gr.w.saturating_sub(2 * mw + gap) / 2 };
    left -= left % sx;
    let top = gr.h - mh;
    ([left, left + mw + gap], top, mw, mh)
}

fn vu_layout(gr: &Grid, sx: usize, sy: usize, height: f32, small: bool) -> ([usize; 2], usize, usize, usize) {
    meter_layout(gr, sx, sy, height, 0.52, small)
}

/// VU Neon: zwei runde Instrumente auf dunklem Glas. Ein Ring aus Segmenten leuchtet bis zur Zeigerlage auf
/// (Türkis, Magenta, ab 0 dB Rot bis Weißglut), der Zeiger glüht und zieht einen Lichtschweif, die Spitze
/// bleibt als heller Strich stehen, die Lünette pulsiert im Takt, unten blitzt die Peak-Leuchte.
// (VU Neon ist runder und höher als die Balken, darum 1,7-fache Höhe)
fn draw_vu_neon(img: &mut [[f32; 3]], gr: &Grid, sx: usize, sy: usize, bars: &Bars, height: f32, small: bool) {
    let (xs, top, mw, mh) = meter_layout(gr, sx, sy, height * 1.7, 0.92, small);
    let a = gr.aspect;
    let glass = [0.015, 0.02, 0.04];
    let segs = 36;
    for (m, &x0) in xs.iter().enumerate() {
        let (cx, cy) = (x0 as f32 + mw as f32 * 0.5, (top as f32 + mh as f32 * 0.52) * a);
        let radius = (mw as f32 * 0.5).min(mh as f32 * a * 0.5) * 0.98;
        let needle = (bars.needle[m].min(1.04) * 2.0 - 1.0) * eqbars::NEON_SWING;
        let level = bars.needle[m].clamp(0.0, 1.0);
        let bezel = eqbars::mix([0.25, 0.28, 0.33], [0.4, 0.9, 1.0], bars.pulse * 0.8);
        for y in top..(top + mh).min(gr.h) {
            for x in x0..(x0 + mw).min(gr.w) {
                let (dx, dy) = (x as f32 + 0.5 - cx, cy - (y as f32 + 0.5) * a);
                let r = (dx * dx + dy * dy).sqrt() / radius;
                let ang = dx.atan2(dy);
                let pos = (ang / eqbars::NEON_SWING + 1.0) * 0.5;
                // Grund: dunkles Glas, zur Mitte etwas heller; außerhalb der Scheibe dunkles Gehäuse
                let mut c = if r > 1.0 { [0.01, 0.01, 0.015] } else { eqbars::mix(glass, [0.05, 0.07, 0.12], 1.0 - r) };
                if (0.93..1.0).contains(&r) {
                    c = bezel;
                }
                let on_arc = (0.0..=1.0).contains(&pos);
                // Leuchtring aus Segmenten mit Fugen
                if on_arc && (0.7..0.86).contains(&r) {
                    let sp = pos * segs as f32;
                    if sp.fract() < 0.72 {
                        let t = (sp.floor() + 0.5) / segs as f32;
                        let lit = t <= level;
                        c = if lit { eqbars::neon(t) } else { eqbars::mix(glass, eqbars::neon(t), 0.16) };
                    }
                }
                // Spitze: heller Strich auf dem Ring
                let peak_a = (bars.vu_peak[m] * 2.0 - 1.0) * eqbars::NEON_SWING;
                if (0.66..0.9).contains(&r) && (ang - peak_a).abs() * r * radius < 0.8 && bars.vu_peak[m] > level + 0.02 {
                    c = [1.0, 1.0, 1.0];
                }
                // Lichtschweif: frühere Zeigerlagen, nach hinten schwächer
                if r < 0.68 && r > 0.12 {
                    for (k, &tp) in bars.trail[m].iter().enumerate().rev() {
                        let ta = (tp.min(1.04) * 2.0 - 1.0) * eqbars::NEON_SWING;
                        if (ang - ta).abs() * r * radius < 0.7 {
                            c = eqbars::mix(c, [0.2, 0.8, 1.0], 0.55 * (1.0 - k as f32 / eqbars::TRAIL as f32));
                        }
                    }
                }
                // Zeiger: weißer Kern mit türkisem Saum
                let (ns, nc) = needle.sin_cos();
                let across = (dx * nc - dy * ns).abs();
                let along = dx * ns + dy * nc;
                if along > 0.0 && along < radius * 0.7 {
                    if across < 0.55 {
                        c = [0.95, 1.0, 1.0];
                    } else if across < 1.4 {
                        c = eqbars::mix(c, [0.2, 0.9, 1.0], 0.6);
                    }
                }
                // Nabe aus Chrom
                if r < 0.12 {
                    c = eqbars::mix([0.35, 0.38, 0.42], [0.9, 0.92, 0.95], 1.0 - r / 0.12);
                }
                // Peak-Leuchte unten in der Mitte
                let (lx, ly) = (dx / radius, dy / radius);
                if (lx * lx + (ly + 0.55) * (ly + 0.55)).sqrt() < 0.07 {
                    c = eqbars::mix([0.15, 0.02, 0.02], [1.0, 0.15, 0.1], bars.flash[m]);
                }
                img[y * gr.w + x] = c;
            }
        }
    }
}

/// Zwei analoge VU-Meter (links/rechts): hinterleuchtete cremefarbene Skala mit Bogen, Marken und roter Zone ab 0 dB,
/// schwarzer Zeiger aus einem Drehpunkt unterhalb der Skala, dunkler Rand
fn draw_vu(img: &mut [[f32; 3]], gr: &Grid, sx: usize, sy: usize, bars: &Bars, height: f32, small: bool) {
    let (xs, top, mw, mh) = vu_layout(gr, sx, sy, height, small);
    let a = gr.aspect;
    for (m, &x0) in xs.iter().enumerate() {
        // Drehpunkt mittig, etwas unterhalb der Skala; Längen in Bildpunktbreiten
        let (cx, cy) = (x0 as f32 + mw as f32 * 0.5, (top + mh) as f32 * a + mw as f32 * 0.12);
        let radius = mw as f32 * 0.5;
        let needle = (bars.needle[m] * 2.0 - 1.0) * eqbars::VU_SWING;
        let (ns, nc) = needle.sin_cos();
        for y in top..(top + mh).min(gr.h) {
            for x in x0..(x0 + mw).min(gr.w) {
                let edge = x == x0 || x + 1 == x0 + mw || y == top || y + 1 == top + mh;
                let (dx, dy) = (x as f32 + 0.5 - cx, cy - (y as f32 + 0.5) * a);
                let r = (dx * dx + dy * dy).sqrt();
                let ang = dx.atan2(dy);
                let pos = (ang / eqbars::VU_SWING + 1.0) * 0.5;
                // Grundfarbe: warmes Creme, zur Mitte heller (Licht hinter der Skala), zum Rand dunkler
                let u = ((x - x0) as f32 + 0.5) / mw as f32 - 0.5;
                let v = ((y - top) as f32 + 0.5) / mh as f32 - 0.6;
                let glow = (1.0 - 1.2 * (u * u + v * v)).clamp(0.55, 1.0);
                let mut c = [0.98 * glow, 0.88 * glow, 0.62 * glow];
                let on_scale = (0.0..=1.0).contains(&pos);
                // Bogen: dünn schwarz, ab 0 dB dick rot
                let red = pos >= eqbars::VU_RED;
                let band = if red { 1.3 } else { 0.85 };
                if on_scale && (r - radius * 0.84).abs() < band {
                    c = if red { [0.85, 0.08, 0.06] } else { [0.08, 0.07, 0.06] };
                }
                // Marken
                for &(mp, _) in &eqbars::VU_MARKS {
                    let ma = (mp * 2.0 - 1.0) * eqbars::VU_SWING;
                    if (ang - ma).abs() * r < 0.6 && r > radius * 0.84 && r < radius * 0.97 {
                        c = if mp >= eqbars::VU_RED { [0.85, 0.08, 0.06] } else { [0.08, 0.07, 0.06] };
                    }
                }
                // Zeiger: Abstand zur Zeigerlinie, nur oberhalb des Drehpunkts und bis knapp über den Bogen
                let along = dx * ns + dy * nc;
                let across = dx * nc - dy * ns;
                if across.abs() < 0.55 && along > 0.0 && along < radius * 1.02 {
                    c = [0.02, 0.02, 0.02];
                }
                if edge {
                    c = [0.06, 0.05, 0.05];
                }
                img[y * gr.w + x] = c;
            }
        }
    }
}

// ---------- Ausgabe ans Terminal ----------

/// Farbe innerhalb der Toleranz: dann wird die schon eingestellte Farbe weiterverwendet
fn near(a: [u8; 3], b: [u8; 3], tol: i16) -> bool {
    (0..3).all(|i| (a[i] as i16 - b[i] as i16).abs() <= tol)
}

/// Unterhalb dieser Abweichung (von 255) wird keine neue Farbe gesendet; klein, damit Verläufe stufenlos bleiben
const REUSE: i16 = 3;
/// Unterhalb dieser Änderung zum letzten Bild bleibt eine Zelle stehen
const KEEP: i16 = 2;

struct Screen {
    cols: usize,
    rows: usize,
    /// Bildpunkte je Zeichen: 2 × 3 im Feinraster, sonst 1 × 2
    sx: usize,
    sy: usize,
    /// Bild in Bildschirmwerten 0..1
    img: Vec<[f32; 3]>,
    /// Nachleuchten: was zuletzt gezeigt wurde
    glow: Vec<[f32; 3]>,
    cells: Vec<Glyph>,
    /// Was das Terminal gerade zeigt; None = muss neu gezeichnet werden
    shown: Vec<Option<Glyph>>,
    out: Vec<u8>,
}

impl Screen {
    fn new(cols: u16, rows: u16, fine: bool) -> Screen {
        let (cols, rows) = (cols.max(1) as usize, rows.max(1) as usize);
        let (sx, sy) = if fine { (2, 3) } else { (1, 2) };
        let n = cols * rows * sx * sy;
        Screen {
            cols,
            rows,
            sx,
            sy,
            img: vec![[0.0; 3]; n],
            glow: Vec::new(),
            cells: vec![Glyph { ch: ' ', fg: [0; 3], bg: [0; 3] }; cols * rows],
            shown: vec![None; cols * rows],
            out: Vec::with_capacity(1 << 20),
        }
    }

    fn grid(&self) -> Grid {
        // Ein Zeichen ist etwa doppelt so hoch wie breit
        Grid { w: self.cols * self.sx, h: self.rows * self.sy, aspect: 2.0 * self.sx as f32 / self.sy as f32 }
    }

    /// Nachleuchten: Helles verlischt weich statt hart (`tau` = Abklingzeit in Sekunden, 0 = aus)
    fn afterglow(&mut self, tau: f32, dt: f32) {
        if tau <= 0.0 || self.glow.len() != self.img.len() {
            self.glow = self.img.clone();
            return;
        }
        let k = (-dt / tau).exp();
        for (g, c) in self.glow.iter_mut().zip(self.img.iter_mut()) {
            for i in 0..3 {
                g[i] = c[i].max(g[i] * k);
            }
            *c = *g;
        }
    }

    /// Für jedes Zeichen Muster und zwei Farben wählen (auf mehrere Prozessorkerne verteilt)
    fn fit(&mut self) {
        let (cols, sx, sy) = (self.cols, self.sx, self.sy);
        let img = &self.img;
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 8);
        let rows_per = self.rows.div_ceil(threads).max(1);
        std::thread::scope(|sc| {
            for (i, chunk) in self.cells.chunks_mut(rows_per * cols).enumerate() {
                sc.spawn(move || {
                    for (j, out) in chunk.iter_mut().enumerate() {
                        *out = fit_cell(img, cols, sx, sy, i * rows_per + j / cols, j % cols);
                    }
                });
            }
        });
    }

    /// Cava- und Regenbogen-Stil als Zeichen über dem Bild: Balken aus 2 Spalten (1 Spalte Abstand), oben mit
    /// Achtel-Blöcken stufenlos abgeschlossen, fallende Spitze als feiner Strich; dazwischen bleibt das Bild
    fn draw_bars_smooth(&mut self, bars: &Bars, rows_b: usize, x0: usize, style: EqStyle) {
        let top = self.rows.saturating_sub(rows_b);
        let levels = (rows_b * 8) as f32;
        let n = bars.h.len();
        for row in top..self.rows {
            let from_bottom = self.rows - 1 - row;
            let t = (from_bottom as f32 + 0.5) / rows_b as f32;
            for col in 0..self.cols {
                let rel = col as isize - x0 as isize;
                if rel < 0 || rel % 3 == 2 || (rel / 3) as usize >= n {
                    continue;
                }
                let bar = (rel / 3) as usize;
                let x = bar as f32 / (n.max(2) - 1) as f32;
                let idx = row * self.cols + col;
                let under = self.cells[idx];
                // Hintergrund eines angeschnittenen Zeichens: die mittlere Farbe des Bilds darunter
                let bgc = [0, 1, 2].map(|i| ((under.fg[i] as u16 + under.bg[i] as u16) / 2) as u8);
                // Ruhestellung: unten immer mindestens ein Achtel
                let fill = (bars.h[bar] * levels).max(1.0) - (from_bottom * 8) as f32;
                let peak = (bars.peak[bar] * levels - (from_bottom * 8) as f32).floor();
                let c = quant(eqbars::color(style, x, t / bars.axis(), false), 0.0);
                if fill >= 7.5 {
                    self.cells[idx] = Glyph { ch: '█', fg: c, bg: bgc };
                } else if fill >= 0.5 {
                    let k = (fill.round() as u32).clamp(1, 7);
                    self.cells[idx] = Glyph { ch: char::from_u32(0x2580 + k).unwrap_or('▄'), fg: c, bg: bgc };
                } else if (0.0..8.0).contains(&peak) && bars.peak[bar] > bars.h[bar] + 0.02 {
                    let pc = quant(eqbars::color(style, x, t / bars.axis(), true), 0.0);
                    let ch = if peak >= 4.0 { '▔' } else { '▁' };
                    self.cells[idx] = Glyph { ch, fg: pc, bg: bgc };
                }
            }
        }
    }

    /// Beschriftung der VU-Meter als Zeichen: „VU“ unten in der Mitte, „L“/„R“ unten links
    fn label_vu(&mut self, gr: &Grid, height: f32, small: bool) {
        let (xs, top, mw, mh) = vu_layout(gr, self.sx, self.sy, height, small);
        let row = (top + mh * 3 / 4) / self.sy;
        if row >= self.rows {
            return;
        }
        for (m, &x0) in xs.iter().enumerate() {
            // Hintergrund: die mittlere Farbe der Skala an dieser Stelle
            let face = |cells: &[Glyph], col: usize| {
                let g = cells[row * self.cols + col];
                [0, 1, 2].map(|i| ((g.fg[i] as u16 + g.bg[i] as u16) / 2) as u8)
            };
            let mid = (x0 + mw / 2) / self.sx;
            let corner = (x0 + mw / 8) / self.sx + 1;
            for (col, text) in [(mid.saturating_sub(1), "VU"), (corner, if m == 0 { "L" } else { "R" })] {
                for (k, ch) in text.chars().enumerate() {
                    let c = col + k;
                    if c < self.cols {
                        let bg = face(&self.cells, c);
                        self.cells[row * self.cols + c] = Glyph { ch, fg: [40, 32, 24], bg };
                    }
                }
            }
        }
    }

    /// Beschriftung von VU Neon: „L“/„R“ oben im Glas, darunter die dB-Anzeige in Türkis
    fn label_vu_neon(&mut self, gr: &Grid, bars: &Bars, height: f32, small: bool) {
        let (xs, top, mw, mh) = meter_layout(gr, self.sx, self.sy, height * 1.7, 0.92, small);
        for (m, &x0) in xs.iter().enumerate() {
            let mid = (x0 + mw / 2) / self.sx;
            let db = eqbars::vu_db(bars.needle[m]);
            let texts = [((top + mh * 30 / 100) / self.sy, if m == 0 { "L".to_string() } else { "R".to_string() }), ((top + mh * 70 / 100) / self.sy, format!("{db:+.0} dB"))];
            for (row, text) in texts {
                if row >= self.rows {
                    continue;
                }
                let n = text.chars().count();
                for (k, ch) in text.chars().enumerate() {
                    let c = (mid + k).saturating_sub(n / 2);
                    if c < self.cols {
                        let g = self.cells[row * self.cols + c];
                        let bg = [0, 1, 2].map(|i| ((g.fg[i] as u16 + g.bg[i] as u16) / 2) as u8);
                        self.cells[row * self.cols + c] = Glyph { ch, fg: [90, 230, 255], bg };
                    }
                }
            }
        }
    }

    /// Nur geänderte Zellen ausgeben; Farbe und Cursor nur setzen, wenn nötig
    fn encode(&mut self, status: Option<&str>) {
        let out = &mut self.out;
        out.clear();
        out.extend_from_slice(b"\x1b[?2026h");
        let (mut fg, mut bg): (Option<[u8; 3]>, Option<[u8; 3]>) = (None, None);
        let mut cur: Option<(usize, usize)> = None;
        // Hilfe und Zustand: an den Trennpunkten umbrechen, so viele Zeilen wie nötig (höchstens die halbe Höhe)
        let lines = status.map(|t| wrap_status(t, self.cols)).unwrap_or_default();
        let lines = &lines[..lines.len().min(self.rows / 2)];
        let first_status = self.rows - lines.len();
        let mut buf = [0u8; 4];
        for row in 0..first_status {
            for col in 0..self.cols {
                let idx = row * self.cols + col;
                let g = self.cells[idx];
                if let Some(old) = self.shown[idx] {
                    // Winzige Farbschwankungen nicht senden: spart viel Datenmenge
                    let fg_same = g.ch == ' ' || near(old.fg, g.fg, KEEP);
                    let bg_same = g.ch == '█' || near(old.bg, g.bg, KEEP);
                    if old.ch == g.ch && fg_same && bg_same {
                        continue;
                    }
                }
                if cur != Some((row, col)) {
                    let _ = write!(out, "\x1b[{};{}H", row + 1, col + 1);
                }
                let mut shown = g;
                if g.ch != '█' {
                    shown.bg = match bg {
                        Some(c) if near(c, g.bg, REUSE) => c,
                        _ => {
                            let _ = write!(out, "\x1b[48;2;{};{};{}m", g.bg[0], g.bg[1], g.bg[2]);
                            bg = Some(g.bg);
                            g.bg
                        }
                    };
                }
                if g.ch != ' ' {
                    shown.fg = match fg {
                        Some(c) if near(c, g.fg, REUSE) => c,
                        _ => {
                            let _ = write!(out, "\x1b[38;2;{};{};{}m", g.fg[0], g.fg[1], g.fg[2]);
                            fg = Some(g.fg);
                            g.fg
                        }
                    };
                }
                out.extend_from_slice(g.ch.encode_utf8(&mut buf).as_bytes());
                self.shown[idx] = Some(shown);
                cur = Some((row, col + 1));
            }
        }
        for (i, text) in lines.iter().enumerate() {
            let row = first_status + i;
            let _ = write!(out, "\x1b[{};1H\x1b[0m\x1b[48;2;6;9;20m\x1b[38;2;150;182;255m", row + 1);
            let mut line: String = text.chars().take(self.cols).collect();
            while line.chars().count() < self.cols {
                line.push(' ');
            }
            out.extend_from_slice(line.as_bytes());
            for c in 0..self.cols {
                self.shown[row * self.cols + c] = None;
            }
        }
        out.extend_from_slice(b"\x1b[0m\x1b[?2026l");
    }

    /// Für Tests: Zeichen so als Bild malen, wie das Terminal sie zeigt (je Zeichen 8 × 16 Pixel)
    fn raster(&self) -> (usize, usize, Vec<u8>) {
        let (cw, ch) = (8usize, 16usize);
        let (w, h) = (self.cols * cw, self.rows * ch);
        let mut px = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let g = self.cells[(y / ch) * self.cols + x / cw];
                let (u, v) = (((x % cw) as f32 + 0.5) / cw as f32, ((y % ch) as f32 + 0.5) / ch as f32);
                let on = match g.ch {
                    ' ' => false,
                    '█' => true,
                    '▀' => v < 0.5,
                    '▌' => u < 0.5,
                    '▐' => u >= 0.5,
                    '▔' => v < 0.125,
                    '▏' => u < 0.125,
                    '▕' => u >= 0.875,
                    '🭽' => v < 0.125 || u < 0.125,
                    '🭾' => v < 0.125 || u >= 0.875,
                    c if ('\u{2581}'..='\u{2587}').contains(&c) => v >= 1.0 - (c as u32 - 0x2580) as f32 / 8.0,
                    c if ('\u{1FB00}'..='\u{1FB3B}').contains(&c) => {
                        let mut m = c as u32 - 0x1FB00 + 1;
                        if m >= 21 {
                            m += 1;
                        }
                        if m >= 42 {
                            m += 1;
                        }
                        let bit = (v * 3.0).min(2.0) as u32 * 2 + (u >= 0.5) as u32;
                        m >> bit & 1 == 1
                    }
                    _ => false,
                };
                px.extend_from_slice(if on { &g.fg } else { &g.bg });
            }
        }
        (w, h, px)
    }
}

// ---------- Ablauf ----------

struct Turn {
    dragging: Option<(f32, Instant)>,
    last_move: Option<Instant>,
}

fn restore_terminal() {
    let mut so = std::io::stdout();
    let _ = execute!(so, event::DisableMouseCapture, cursor::Show, terminal::LeaveAlternateScreen);
    let _ = terminal::disable_raw_mode();
}

fn seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1)
}

const HELP: &str = "Leertaste Auto · ←/→ drehen · Mausrad/Ziehen · M Spiegel · T Tunnel · F Feinraster · G Nachleuchten · A Wiedergabe/Mikrofon/aus · B Equalizer-Stil/aus · R ruhig · E Guckloch · O Öl · S schütteln · N neu · +/− zoomen · [ ] Füllmenge · H Hilfe · Q Ende";

/// Zustand und Tasten auf Zeilen der Breite `cols` verteilen; umgebrochen wird nur an den Trennpunkten „ · “ und „ │ “
fn wrap_status(text: &str, cols: usize) -> Vec<String> {
    let mut parts: Vec<&str> = Vec::new();
    for (i, group) in text.split(" │ ").enumerate() {
        for (j, p) in group.split(" · ").enumerate() {
            // Der Tastenteil beginnt immer auf einer neuen Zeile
            parts.push(if i > 0 && j == 0 { "\n" } else { "" });
            parts.push(p.trim());
        }
    }
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut fresh = false;
    for p in parts {
        if p == "\n" {
            fresh = true;
            continue;
        }
        if p.is_empty() {
            continue;
        }
        let need = if cur.is_empty() { p.chars().count() + 1 } else { cur.chars().count() + 3 + p.chars().count() };
        if !cur.is_empty() && (fresh || need > cols) {
            lines.push(std::mem::take(&mut cur));
        }
        fresh = false;
        if cur.is_empty() {
            cur = format!(" {p}");
        } else {
            cur.push_str(" · ");
            cur.push_str(p);
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

fn glow_name(g: f32) -> &'static str {
    match g {
        g if g <= 0.0 => "aus",
        g if g < 0.5 => "kurz",
        g if g < 0.8 => "mittel",
        _ => "lang",
    }
}

/// Zustandszeile: was gerade eingeschaltet ist, dahinter die Tasten
fn status_line(s: &Settings, m: &Levels, music_ok: bool) -> String {
    let src = if s.music_source == settings::Source::Microphone { "Mikrofon" } else { "Wiedergabe" };
    let music = if !s.music {
        "Musik aus".to_string()
    } else if !music_ok {
        format!("{src}: keine Tonquelle")
    } else if m.active && m.bpm > 0.0 {
        format!("♪ {src} {:.0} BPM", m.bpm)
    } else if m.active {
        format!("♪ {src}")
    } else {
        format!("♪ {src}, wartet auf Musik")
    };
    format!(
        " Kaleidoskop · {}{} · {} · {} · Equalizer {} · Nachleuchten {}{} │ {}",
        if s.term_tunnel { "Tunnel" } else { "Klassisch" },
        "",
        if s.term_fine { "Feinraster" } else { "Halbblöcke" },
        music,
        if s.eq_bars { s.eq_style.label() } else { "aus" },
        glow_name(s.term_glow),
        if s.term_calm { " · ruhig" } else { "" },
        HELP
    )
}

/// Musik und Zeit für ein Bild: Belichtung pulsiert mit den Bässen, der Tunnel fliegt im Takt
struct Show {
    z: f32,
    beat_env: f32,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(dir) = pieces::asset_dir() else {
        eprintln!("Die Glasteile (assets/pieces.json und pieces.bin) wurden nicht gefunden.");
        std::process::exit(1);
    };
    let lib = Library::load(&dir).unwrap_or_else(|e| {
        eprintln!("Die Glasteile konnten nicht geladen werden: {e}");
        std::process::exit(1);
    });
    let maps = Maps::build(&lib);
    let mut s = Settings::load_from(SETTINGS_FILE);
    s.enforce_vivid();
    let saved = s.clone();
    // Messmodus mit fester Füllung, damit Vergleichsbilder dasselbe zeigen
    let bench = args.iter().any(|a| a == "--bench");
    let mut c = Contents::new(&s, if bench { 7 } else { seed() }, lib);
    c.phys.omega = if s.auto_rotate { s.speed } else { 0.0 };
    let mut cell = Cell::new();
    let mut dummy_tf = Vec::new();
    let mut bars = Bars::new();
    let mut show = Show { z: 0.0, beat_env: 0.0 };

    // Messmodus ohne Terminal: Bilder rechnen und Datenmenge zählen
    // (--tunnel, --half, --calm, --glow, --no-oled, --eq Stil, --bars mit erzeugtem Spektrum, --png Datei für das letzte Bild)
    if let Some(i) = args.iter().position(|a| a == "--bench") {
        let (cols, rows) = args.get(i + 1).and_then(|v| v.split_once('x')).map(|(a, b)| (a.parse().unwrap_or(240), b.parse().unwrap_or(60))).unwrap_or((240, 60));
        let flag = |f: &str| args.iter().any(|a| a == f);
        s.term_tunnel = flag("--tunnel");
        s.term_fine = !flag("--half");
        s.term_calm = flag("--calm");
        s.term_glow = if flag("--glow") { 0.65 } else { 0.0 };
        s.term_oled = !flag("--no-oled");
        if let Some(st) = args.iter().position(|a| a == "--eq").and_then(|i| args.get(i + 1)) {
            s.eq_style = settings::EqStyle::ALL.into_iter().find(|e| format!("{e:?}").eq_ignore_ascii_case(st)).unwrap_or(s.eq_style);
        }
        let mut scr = Screen::new(cols, rows, s.term_fine);
        let (mut bytes, frames, t0) = (0usize, 300, Instant::now());
        let dt = 1.0 / 60.0;
        for f in 0..frames {
            c.advance(&s, dt, &mut dummy_tf);
            // Erzeugte Musik: Bässe im Takt, darüber ein wanderndes Spektrum
            let t = f as f32 * dt;
            let mut m = Levels::default();
            if flag("--bars") {
                m.active = true;
                m.beat = (-((t * 2.0).fract()) * 6.0).exp();
                m.bass = 0.4 + 0.5 * m.beat;
                m.left = 0.55 + 0.4 * m.beat;
                m.right = 0.5 + 0.3 * m.beat;
                for k in 0..SPEC {
                    let x = k as f32 / SPEC as f32;
                    m.spectrum[k] = (0.75 * (-x * 2.0).exp() + 0.35 * (0.5 + 0.5 * (x * 11.0 - t * 3.0).sin())) * (0.7 + 0.3 * m.beat);
                }
            }
            frame(&mut scr, &mut cell, &c, &maps, &s, &m, &mut bars, &mut show, dt);
            scr.encode(None);
            bytes += scr.out.len();
        }
        let ms = t0.elapsed().as_secs_f32() * 1000.0 / frames as f32;
        if let Some(path) = args.iter().position(|a| a == "--png").and_then(|i| args.get(i + 1)) {
            let (w, h, px) = scr.raster();
            let file = std::io::BufWriter::new(std::fs::File::create(path).expect("Bilddatei"));
            let mut enc = png::Encoder::new(file, w as u32, h as u32);
            enc.set_color(png::ColorType::Rgb);
            enc.write_header().and_then(|mut wr| wr.write_image_data(&px)).expect("PNG");
        }
        eprintln!("{cols}×{rows} Zeichen: {ms:.2} ms je Bild, {:.0} kB je Bild, {:.1} MB/s bei 60 Bildern/s", bytes as f32 / frames as f32 / 1024.0, bytes as f32 / frames as f32 * 60.0 / 1e6);
        return;
    }

    let fps: f32 = args.iter().position(|a| a == "--fps").and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok()).unwrap_or(60.0);
    std::panic::set_hook(Box::new(|info| {
        restore_terminal();
        eprintln!("{info}");
    }));
    let mut so = std::io::stdout();
    terminal::enable_raw_mode().expect("Terminal");
    let _ = execute!(so, terminal::EnterAlternateScreen, cursor::Hide, event::EnableMouseCapture, terminal::Clear(terminal::ClearType::All));
    let (cols, rows) = terminal::size().unwrap_or((80, 24));
    let mut scr = Screen::new(cols, rows, s.term_fine);
    let mut turn = Turn { dragging: None, last_move: None };
    let mut status_until = Instant::now() + Duration::from_secs(5);
    let mut last = Instant::now();
    let mut period;
    let mut busy_avg = 1.0 / fps.max(1.0);
    let mut key_nudge = 0.0f32;
    // Musik: mitlesen, was gerade abgespielt wird (wie Cava); fehlt die Tonquelle, läuft alles ohne
    let mut audio: Option<Audio> = None;
    let mut audio_tried = false;
    let mut music = Levels::default();
    // Messung für Tests: Bilder pro Sekunde und Datenmenge, auf Wunsch nach einigen Sekunden beenden
    let quit_after = std::env::var("KAL_TEST_QUIT").ok().and_then(|v| v.parse::<f32>().ok());
    let log = std::env::var("KAL_TERM_LOG").ok();
    let (run_start, mut frames, mut bytes_total) = (Instant::now(), 0u64, 0u64);

    'main: loop {
        let frame_start = Instant::now();
        while event::poll(Duration::ZERO).unwrap_or(false) {
            let Ok(ev) = event::read() else { break };
            match ev {
                Event::Resize(w, h) => {
                    scr = Screen::new(w, h, s.term_fine);
                    let _ = execute!(so, terminal::Clear(terminal::ClearType::All));
                }
                Event::Key(k) if k.kind != KeyEventKind::Release => {
                    status_until = status_until.max(Instant::now() + Duration::from_millis(1500));
                    match k.code {
                        KeyCode::Char('q') | KeyCode::Esc => break 'main,
                        KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => break 'main,
                        KeyCode::Char(' ') => s.auto_rotate = !s.auto_rotate,
                        KeyCode::Left => key_nudge += 0.35,
                        KeyCode::Right => key_nudge -= 0.35,
                        KeyCode::Char('m') => s.mirror = s.mirror.next(false, s.term_tunnel),
                        KeyCode::Char('M') => s.mirror = s.mirror.next(true, s.term_tunnel),
                        KeyCode::Char('e') | KeyCode::Char('E') => s.eyepiece = !s.eyepiece,
                        KeyCode::Char('o') | KeyCode::Char('O') => s.chamber = if s.chamber == Chamber::Oil { Chamber::Dry } else { Chamber::Oil },
                        KeyCode::Char('s') | KeyCode::Char('S') => c.phys.shake(&mut c.rng),
                        KeyCode::Char('n') | KeyCode::Char('N') => {
                            c.refill(&s);
                            dummy_tf.clear();
                        }
                        KeyCode::Char('t') | KeyCode::Char('T') => s.term_tunnel = !s.term_tunnel,
                        KeyCode::Char('f') | KeyCode::Char('F') => {
                            s.term_fine = !s.term_fine;
                            scr = Screen::new(scr.cols as u16, scr.rows as u16, s.term_fine);
                        }
                        KeyCode::Char('g') | KeyCode::Char('G') => {
                            s.term_glow = match s.term_glow {
                                g if g <= 0.0 => 0.35,
                                g if g < 0.5 => 0.65,
                                g if g < 0.8 => 0.9,
                                _ => 0.0,
                            }
                        }
                        // A: Wiedergabe → Mikrofon → aus → Wiedergabe; die Tonquelle wird dabei neu geöffnet
                        KeyCode::Char('a') | KeyCode::Char('A') => {
                            if !s.music {
                                s.music = true;
                                s.music_source = settings::Source::Playback;
                            } else if s.music_source == settings::Source::Playback {
                                s.music_source = settings::Source::Microphone;
                            } else {
                                s.music = false;
                            }
                            audio = None;
                            music = Levels::default();
                            audio_tried = false;
                        }
                        KeyCode::Char('b') | KeyCode::Char('B') => settings::cycle_eq(&mut s.eq_bars, &mut s.eq_style),
                        KeyCode::Char('r') | KeyCode::Char('R') => s.term_calm = !s.term_calm,
                        KeyCode::Char('+') | KeyCode::Char('=') => s.size = (s.size * 1.15).min(1.6),
                        KeyCode::Char('-') => s.size = (s.size / 1.15).max(0.012),
                        KeyCode::Char(']') => s.fill = (s.fill + 0.05).min(1.2),
                        KeyCode::Char('[') => s.fill = (s.fill - 0.05).max(0.3),
                        KeyCode::Char('h') | KeyCode::Char('H') => {
                            status_until = if status_until > Instant::now() + Duration::from_secs(2) {
                                Instant::now()
                            } else {
                                Instant::now() + Duration::from_secs(3600)
                            };
                        }
                        _ => {}
                    }
                }
                Event::Mouse(m) => {
                    // Lage relativ zur Mitte in Zeichenbreiten; ein Zeichen ist etwa doppelt so hoch wie breit
                    let (x, y) = (m.column as f32 + 0.5 - scr.cols as f32 / 2.0, (m.row as f32 + 0.5) * 2.0 - scr.rows as f32);
                    let a = (-y).atan2(x);
                    match m.kind {
                        MouseEventKind::ScrollUp => c.phys.omega = (c.phys.omega - 0.15).clamp(-4.0, 4.0),
                        MouseEventKind::ScrollDown => c.phys.omega = (c.phys.omega + 0.15).clamp(-4.0, 4.0),
                        MouseEventKind::Down(MouseButton::Left) => turn.dragging = Some((a, Instant::now())),
                        MouseEventKind::Drag(MouseButton::Left) => {
                            if let Some((a0, t0)) = turn.dragging {
                                let mut da = a - a0;
                                if da > std::f32::consts::PI {
                                    da -= std::f32::consts::TAU;
                                }
                                if da < -std::f32::consts::PI {
                                    da += std::f32::consts::TAU;
                                }
                                let dts = t0.elapsed().as_secs_f32().max(0.008);
                                let wv = (da / dts).clamp(-6.0, 6.0);
                                c.phys.omega += (wv - c.phys.omega) * 0.4;
                                turn.dragging = Some((a, Instant::now()));
                                turn.last_move = Some(Instant::now());
                            }
                        }
                        MouseEventKind::Up(_) => turn.dragging = None,
                        _ => {}
                    }
                }
                _ => {}
            }
        }

        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f32().min(0.25);
        last = now;
        // Musik ein- und ausschalten
        if s.music && !audio_tried {
            audio_tried = true;
            audio = Audio::start(s.music_source);
        }
        if !s.music && audio.is_some() {
            audio = None;
            music = Levels::default();
        }
        if let Some(a) = &mut audio {
            music = a.update(dt, s.music_sens);
        }
        let react = if s.term_calm { 0.5 } else { 1.0 };
        // Drehung: gleichmäßig wie ein Motor; Ziehen, Mausrad und Pfeiltasten greifen ein
        if turn.dragging.is_some() {
            if turn.last_move.is_none_or(|t| now.duration_since(t).as_secs_f32() > 0.05) {
                c.phys.omega *= (-dt * 10.0).exp();
            }
        } else {
            c.phys.omega += key_nudge;
            key_nudge = 0.0;
            // Jeder Bass-Schlag gibt der Kammer einen kleinen Schwung, kräftige mehr
            if music.active && music.beat_event && s.auto_rotate {
                let dir = if c.phys.omega >= 0.0 { 1.0 } else { -1.0 };
                c.phys.omega += dir * 0.3 * react * (0.5 + music.accent) * s.music_sens.min(2.0);
            }
            let target = if s.auto_rotate { s.speed } else { 0.0 };
            c.phys.omega += (target - c.phys.omega) * (1.0 - (-dt * 1.5).exp());
        }
        c.advance(&s, dt, &mut dummy_tf);
        frame(&mut scr, &mut cell, &c, &maps, &s, &music, &mut bars, &mut show, dt);
        let status = if Instant::now() < status_until { Some(status_line(&s, &music, audio.is_some())) } else { None };
        scr.encode(status.as_deref());
        if so.write_all(&scr.out).and_then(|_| so.flush()).is_err() {
            break;
        }
        frames += 1;
        bytes_total += scr.out.len() as u64;
        if quit_after.is_some_and(|q| run_start.elapsed().as_secs_f32() > q) {
            break;
        }
        // Das Terminal bestimmt das Tempo: Das Schreiben wartet, bis es die Daten abgenommen hat.
        // Nur wenn es schneller ist als das Ziel, wird bis zum nächsten Bild gewartet.
        // Jedes Bild zeigt die Lage zur echten Uhrzeit, darum bleibt die Bewegung gleichmäßig.
        // Im ruhigen Modus höchstens 24 Bilder/s: läuft dann sparsam nebenbei
        let min_period = 1.0 / if s.term_calm { fps.min(24.0) } else { fps }.max(1.0);
        let busy = frame_start.elapsed().as_secs_f32();
        busy_avg += (busy - busy_avg) * 0.05;
        period = busy_avg.max(min_period);
        if busy < min_period {
            std::thread::sleep(Duration::from_secs_f32(min_period - busy));
        }
        if let Some(path) = &log {
            if frames % 60 == 0 {
                let secs = run_start.elapsed().as_secs_f32();
                let _ = std::fs::write(
                    path,
                    format!(
                        "{}×{} Zeichen: {:.1} Bilder/s, {:.2} MB/s, Takt {:.1} ms, Rechnen {:.1} ms, Musik {} {:.0} BPM\n",
                        scr.cols,
                        scr.rows,
                        frames as f32 / secs,
                        bytes_total as f32 / secs / 1e6,
                        period * 1000.0,
                        busy_avg * 1000.0,
                        if music.active { "an" } else { "still" },
                        music.bpm
                    ),
                );
            }
        }
    }
    restore_terminal();
    if s != saved {
        s.save_to(SETTINGS_FILE);
    }
    std::process::exit(0);
}

/// Ein Bild rechnen: Kammer zeichnen, spiegeln (flach oder als Tunnel), nachleuchten, Zeichen wählen, Balken darüber
#[allow(clippy::too_many_arguments)]
fn frame(scr: &mut Screen, cell: &mut Cell, c: &Contents, maps: &Maps, s: &Settings, m: &Levels, bars: &mut Bars, show: &mut Show, dt: f32) {
    let gr = scr.grid();
    let react = if s.term_calm { 0.5 } else { 1.0 } * s.music_sens.min(2.0);
    let (bass, beat) = if m.active { (m.bass, m.beat) } else { (0.0, 0.0) };
    // Schlag-Hülle: steigt schnell, klingt weich ab, damit nichts hart blitzt
    show.beat_env = if beat > show.beat_env { show.beat_env + (beat - show.beat_env) * (1.0 - (-dt * 40.0).exp()) } else { beat };
    let expo = 2f32.powf(s.exposure) * (1.0 + react * (0.22 * bass + 0.28 * show.beat_env));
    let sub: &[[f32; 2]] = if s.term_calm { &SUB1 } else { &SUB4 };
    let g = mirror_geom(s.mirror);
    let scale = if s.term_tunnel {
        gr.min_dim() * 0.6
    } else if g.limit > 0.0 {
        (0.47 * gr.min_dim() / g.limit) * (s.size / 0.5)
    } else {
        s.size * gr.min_dim() / g.span
    };
    // Etwa 1,5 Kammer-Texel je Bildpunkt, damit die Glasteile scharf, aber nicht flimmernd sind
    cell.resize(((scale * 2.0 * 1.5) as usize).clamp(96, 900));
    let alpha = c.alpha();
    let tfs: Vec<[f32; 3]> = c.phys.pieces.iter().map(|p| lerp_tf(p.prev, p.cur, alpha)).collect();
    let day = [1.0, 0.985, 0.96];
    let bulb = [1.0, 0.8, 0.56];
    let light = Light { col: [0, 1, 2].map(|i| day[i] + (bulb[i] - day[i]) * s.warmth), hot: s.hotspot };
    let _ = unwrap(0.0, c.angle());
    if s.term_tunnel {
        // Flug: ruhig vorwärts, Bässe und Schläge schieben an
        show.z += dt * (0.32 + react * (0.6 * bass + 1.4 * show.beat_env));
        draw_cell(cell, c, maps, mirror_geom(tunnel_mirror(s.mirror)).rect, &light, &tfs);
        tunnel(&mut scr.img, &gr, cell, s, light.col, expo, show.z, sub);
    } else {
        draw_cell(cell, c, maps, g.rect, &light, &tfs);
        mirror(&mut scr.img, &gr, cell, s, light.col, expo, sub);
    }
    let tau = if s.term_glow > 0.0 { 0.06 + 1.1 * s.term_glow * s.term_glow } else { 0.0 };
    scr.afterglow(tau, dt);
    // Ist ein Stil gewählt, steht die Anzeige immer da: ohne Ton in Ruhestellung, damit sie nicht plötzlich auftaucht
    let eq = s.eq_bars;
    if eq {
        // Balkenbreite je Stil: Cava und Regenbogen 3 Spalten, Hi-Fi 4, Spiegel 2
        let n = match s.eq_style {
            EqStyle::Cava | EqStyle::Rainbow => scr.cols / 3,
            EqStyle::Led | EqStyle::Vfd => scr.cols / 4,
            EqStyle::Mirror => scr.cols / 3,
            EqStyle::Vu | EqStyle::VuNeon | EqStyle::VuSmall | EqStyle::VuNeonSmall => 0,
        };
        bars.update(&m.spectrum, n, dt, s.term_calm);
        bars.update_vu(m.left, m.right, m.beat, dt);
        match s.eq_style {
            EqStyle::Led | EqStyle::Vfd => draw_eq_stripes(&mut scr.img, &gr, scr.sx, bars, s.eq_style, s.eq_height),
            EqStyle::Mirror => draw_eq_mirror(&mut scr.img, &gr, scr.sx, bars, s.eq_height),
            EqStyle::Vu | EqStyle::VuSmall => draw_vu(&mut scr.img, &gr, scr.sx, scr.sy, bars, s.eq_height, s.eq_style == EqStyle::VuSmall),
            EqStyle::VuNeon | EqStyle::VuNeonSmall => {
                draw_vu_neon(&mut scr.img, &gr, scr.sx, scr.sy, bars, s.eq_height, s.eq_style == EqStyle::VuNeonSmall)
            }
            EqStyle::Cava | EqStyle::Rainbow => {}
        }
    }
    scr.fit();
    if eq && matches!(s.eq_style, EqStyle::Vu | EqStyle::VuSmall) {
        scr.label_vu(&gr, s.eq_height, s.eq_style == EqStyle::VuSmall);
    }
    if eq && matches!(s.eq_style, EqStyle::VuNeon | EqStyle::VuNeonSmall) {
        scr.label_vu_neon(&gr, bars, s.eq_height, s.eq_style == EqStyle::VuNeonSmall);
    }
    if eq && matches!(s.eq_style, EqStyle::Cava | EqStyle::Rainbow) {
        let rows_b = ((scr.rows as f32 * s.eq_height.clamp(0.08, 0.6)) as usize).max(3);
        let n = bars.h.len();
        let x0 = (scr.cols - (n * 3).saturating_sub(1).min(scr.cols)) / 2;
        scr.draw_bars_smooth(bars, rows_b, x0, s.eq_style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_fits_completely() {
        let s = Settings::default();
        let text = status_line(&s, &Levels::default(), true);
        for cols in [60, 80, 120, 160] {
            let lines = wrap_status(&text, cols);
            eprintln!("--- {cols} Spalten ---");
            for l in &lines {
                eprintln!("{l}");
                assert!(l.chars().count() <= cols, "zu lang: {l}");
            }
            // Jeder Eintrag der Hilfe muss vollständig vorkommen
            let all = lines.join(" · ");
            for part in HELP.split(" · ") {
                assert!(all.contains(part.trim()), "fehlt bei {cols}: {part}");
            }
        }
    }
}
