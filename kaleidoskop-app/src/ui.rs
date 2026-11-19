//! Menü: alle Einstellungen der Browser-Version und dazu Licht, Teile und Qualität.

use egui::{Color32, RichText};

use crate::audio::{Levels, Source};
use crate::pieces::Kind;
use crate::eqbars::{self, Bars};
use crate::settings::{builtin_presets, AutoMirror, Chamber, EqStyle, Mirror, Preset, RotFlip, RotStyle, Settings, EQ_GROUP_INFO, THEMES};

// Mitternachtsdunkel: Akzent in kühlem Mondlicht-Blau, Nebentext in gedämpftem Blaugrau
const ACCENT: Color32 = Color32::from_rgb(150, 182, 255);
const DIM: Color32 = Color32::from_rgb(146, 156, 182);

#[derive(Default)]
pub struct Actions {
    pub refill: bool,
    pub shake: bool,
    pub fullscreen: bool,
    pub quit: bool,
    pub record: bool,
    pub presets_changed: bool,
    pub party: bool,
}

/// Was das Menü anzeigen soll, ohne es zu verändern
pub struct MenuInfo {
    pub fps: f32,
    pub music: Levels,
    pub can_record: bool,
    pub recording: bool,
    pub record_msg: String,
}

fn c32(c: [f32; 3]) -> Color32 {
    Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8)
}

/// Anzahl Balken je Stil; auf schmalen Bildschirmen weniger
pub fn eq_count(style: EqStyle, width_pts: f32) -> usize {
    let narrow = width_pts < 420.0;
    match style {
        EqStyle::Cava | EqStyle::Rainbow => if narrow { 32 } else { 48 },
        EqStyle::Led | EqStyle::Vfd => if narrow { 24 } else { 32 },
        EqStyle::Mirror => if narrow { 40 } else { 64 },
        EqStyle::Vu | EqStyle::VuNeon | EqStyle::VuSmall | EqStyle::VuNeonSmall => 0,
    }
}

/// Fläche senkrecht in Scheiben mit eigener Farbe füllen (für Verläufe)
fn slices(p: &egui::Painter, x0: f32, x1: f32, y_bottom: f32, height: f32, color: impl Fn(f32) -> Color32) {
    let n = ((height / 3.0) as usize).clamp(1, 40);
    let step = height / n as f32;
    for k in 0..n {
        let y1 = y_bottom - k as f32 * step;
        p.rect_filled(egui::Rect::from_min_max(egui::pos2(x0, y1 - step - 0.3), egui::pos2(x1, y1)), 0.0, color((k as f32 + 0.5) / n as f32));
    }
}

/// Equalizer-Anzeige über dem Bild (unter dem Menü) im gewählten Stil
pub fn paint_eq(ctx: &egui::Context, bars: &Bars, style: EqStyle, height: f32) {
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("equalizer")));
    let r = ctx.content_rect();
    let margin = (r.width() * 0.02).clamp(8.0, 24.0);
    let hh = r.height() * height.clamp(0.08, 0.6);
    let bottom = r.bottom() - margin;
    let d = eqbars::DARK.map(|v| (v * 255.0) as u8);
    let dark = Color32::from_rgba_unmultiplied(d[0], d[1], d[2], 235);
    if matches!(style, EqStyle::Vu | EqStyle::VuSmall) {
        paint_vu(&p, r, bars, hh, bottom, style == EqStyle::VuSmall);
        return;
    }
    if matches!(style, EqStyle::VuNeon | EqStyle::VuNeonSmall) {
        paint_vu_neon(&p, r, bars, hh, bottom, style == EqStyle::VuNeonSmall);
        return;
    }
    let n = bars.h.len();
    if n == 0 {
        return;
    }
    let slot = (r.width() - 2.0 * margin) / n as f32;
    let xn = |i: usize| i as f32 / (n.max(2) - 1) as f32;
    let px = 1.0 / ctx.pixels_per_point();
    // Skalenhöhe: so weit, wie die Balken zuletzt gekommen sind; Farbzonen und Punkte richten sich danach
    let axis = bars.axis();
    match style {
        EqStyle::Led | EqStyle::Vfd => {
            // Hi-Fi: feine Leuchtstriche mit dunklen Fugen, jeder Balken dunkel gefasst; blau mit Punkteskala
            let bw = slot * if style == EqStyle::Vfd { 0.62 } else { 0.7 };
            let period = (hh / 40.0).clamp(2.2, 3.6);
            let stripe = (period * 0.5).max(px);
            let edge = 1.5;
            for i in 0..n {
                let x0 = r.left() + margin + i as f32 * slot;
                // Ruhestellung: unten leuchtet immer ein Strich
                let count = ((bars.h[i] * hh / period) as usize).max(1);
                if count > 0 {
                    let top = bottom - count as f32 * period;
                    p.rect_filled(egui::Rect::from_min_max(egui::pos2(x0 - edge, top - edge), egui::pos2(x0 + bw + edge, bottom + edge)), 1.5, dark);
                    for k in 0..count {
                        let y1 = bottom - k as f32 * period;
                        let c = eqbars::color(style, xn(i), (k as f32 * period) / (hh * axis), false);
                        p.rect_filled(egui::Rect::from_min_max(egui::pos2(x0, y1 - stripe), egui::pos2(x0 + bw, y1)), 0.0, c32(c));
                    }
                }
                // stehengebliebene Spitze: ein hellerer Strich, dunkel gefasst
                let pk = (bars.peak[i] * hh / period) as usize;
                if pk > count + 1 {
                    let y1 = bottom - pk as f32 * period;
                    p.rect_filled(egui::Rect::from_min_max(egui::pos2(x0 - edge, y1 - stripe - edge), egui::pos2(x0 + bw + edge, y1 + edge)), 1.0, dark);
                    let c = eqbars::color(style, xn(i), (pk as f32 * period) / (hh * axis), true);
                    p.rect_filled(egui::Rect::from_min_max(egui::pos2(x0, y1 - stripe), egui::pos2(x0 + bw, y1)), 0.0, c32(c));
                }
                if style == EqStyle::Vfd {
                    let dx = x0 + bw + (slot - bw) * 0.5;
                    for j in 1..=eqbars::DOTS {
                        let t = j as f32 / eqbars::DOTS as f32;
                        let y = bottom - t * hh * axis + period;
                        p.circle_filled(egui::pos2(dx, y), 2.8, dark);
                        p.circle_filled(egui::pos2(dx, y), 1.6, c32(eqbars::dot_color(t)));
                    }
                }
            }
        }
        EqStyle::Cava | EqStyle::Rainbow => {
            // Glatte Balken mit Verlauf; Regenbogen dazu mit weichem Schein. Fallende Spitze als feine Linie.
            let bw = slot * 0.66;
            for i in 0..n {
                let x0 = r.left() + margin + i as f32 * slot;
                // Ruhestellung: ein flacher Sockel
                let bh = (bars.h[i] * hh).max(2.0);
                if bh > 0.5 {
                    p.rect_filled(egui::Rect::from_min_max(egui::pos2(x0 - 1.0, bottom - bh - 1.0), egui::pos2(x0 + bw + 1.0, bottom + 1.0)), 1.0, dark);
                    slices(&p, x0, x0 + bw, bottom, bh, |t| c32(eqbars::color(style, xn(i), t * bars.h[i] / axis, false)));
                }
                let pk = bars.peak[i] * hh;
                if pk > bh + 3.0 {
                    let c = eqbars::color(style, xn(i), bars.peak[i] / axis, true);
                    p.rect_filled(egui::Rect::from_min_max(egui::pos2(x0 - 1.0, bottom - pk - 3.0), egui::pos2(x0 + bw + 1.0, bottom - pk + 1.0)), 0.5, dark);
                    p.rect_filled(egui::Rect::from_min_max(egui::pos2(x0, bottom - pk - 2.0), egui::pos2(x0 + bw, bottom - pk)), 0.0, c32(c));
                }
            }
        }
        EqStyle::Mirror => {
            // Spiegel: von der Mittellinie gleich weit nach oben und unten, innen türkis, außen magenta
            let mid = bottom - hh * 0.5;
            let half = hh * 0.5;
            let bw = slot * 0.62;
            p.line_segment([egui::pos2(r.left() + margin, mid), egui::pos2(r.right() - margin, mid)], egui::Stroke::new(1.0, Color32::from_rgb(20, 90, 100)));
            for i in 0..n {
                let x0 = r.left() + margin + i as f32 * slot;
                let e = (bars.h[i] * half).max(1.0);
                if e > 0.5 {
                    p.rect_filled(egui::Rect::from_min_max(egui::pos2(x0 - 1.0, mid - e - 1.0), egui::pos2(x0 + bw + 1.0, mid + e + 1.0)), 1.0, dark);
                    slices(&p, x0, x0 + bw, mid, e, |t| c32(eqbars::color(style, 0.0, t * bars.h[i] / axis, false)));
                    slices(&p, x0, x0 + bw, mid + e, e, |t| c32(eqbars::color(style, 0.0, (1.0 - t) * bars.h[i] / axis, false)));
                }
                let pk = bars.peak[i] * half;
                if pk > e + 3.0 {
                    let c = c32(eqbars::color(style, 0.0, bars.peak[i] / axis, true));
                    for y in [mid - pk, mid + pk] {
                        p.rect_filled(egui::Rect::from_min_max(egui::pos2(x0, y - 1.0), egui::pos2(x0 + bw, y + 1.0)), 0.0, c);
                    }
                }
            }
        }
        EqStyle::Vu | EqStyle::VuNeon | EqStyle::VuSmall | EqStyle::VuNeonSmall => {}
    }
}

/// VU Neon: zwei runde Instrumente auf dunklem Glas, wie ein Drehzahlmesser bei Nacht.
/// Ein Ring aus Segmenten leuchtet bis zur Zeigerlage auf (Türkis, Magenta, ab 0 dB Rot bis Weißglut), jedes
/// leuchtende Segment mit Schein; der Zeiger glüht und zieht einen Lichtschweif; die Spitze bleibt als weißer
/// Strich stehen; die Chromlünette pulsiert im Takt; unten blitzt die Peak-Leuchte, in der Mitte steht der Pegel in dB.
/// Alles deckend gemalt: halbtransparentes Licht würde hier abdunkeln statt leuchten.
/// `small`: halb so groß in der rechten unteren Ecke
fn paint_vu_neon(p: &egui::Painter, r: egui::Rect, bars: &Bars, hh: f32, bottom: f32, small: bool) {
    let dia = (hh * 1.7).min(r.width() * 0.42).min(r.height() * 0.6) * if small { 0.5 } else { 1.0 };
    let rad = dia * 0.5;
    // Abstand: beide Gehäuseränder (je 7) plus Luft, sonst stehen die kleinen Instrumente ineinander
    let gap = dia * 0.12 + 18.0;
    let glass = [0.015, 0.02, 0.04];
    let segs = 48;
    for m in 0..2 {
        let cx = if small { r.right() - (bottom - r.bottom()).abs() - dia * 1.5 - gap * 0.5 - 6.0 } else { r.center().x };
        let c = egui::pos2(cx + (m as f32 - 0.5) * (dia + gap), bottom - rad);
        let at = |pos: f32, rr: f32| {
            let a = (pos * 2.0 - 1.0) * eqbars::NEON_SWING;
            egui::pos2(c.x + a.sin() * rr, c.y - a.cos() * rr)
        };
        let arc = |from: f32, to: f32, rr: f32| -> Vec<egui::Pos2> { (0..=6).map(|k| at(from + (to - from) * k as f32 / 6.0, rr)).collect() };
        // Gehäuse, Chromlünette (pulsiert im Takt) und Glas mit weichem Verlauf zur Mitte
        p.circle_filled(c, rad + 7.0, Color32::from_rgb(8, 8, 11));
        let pulse = bars.pulse;
        for k in 0..6 {
            let f = k as f32 / 5.0;
            let chrome = eqbars::mix([0.18, 0.2, 0.24], [0.75, 0.8, 0.88], 1.0 - (f - 0.4).abs() * 1.6);
            let col = eqbars::mix(chrome, [0.3, 0.95, 1.0], pulse * 0.85);
            p.circle_stroke(c, rad + 5.0 - k as f32, egui::Stroke::new(1.2, c32(col)));
        }
        for k in 0..24 {
            let f = k as f32 / 24.0;
            p.circle_filled(c, rad * (1.0 - f) - 1.0, c32(eqbars::mix(glass, [0.06, 0.09, 0.16], f)));
        }
        let level = bars.needle[m].clamp(0.0, 1.0);
        // Leuchtring aus Segmenten; leuchtende mit drei Schichten Schein
        let (r_ring, w_ring) = (rad * 0.8, rad * 0.11);
        for k in 0..segs {
            let a = k as f32 / segs as f32;
            let b = a + 0.72 / segs as f32;
            let t = (a + b) * 0.5;
            let col = eqbars::neon(t);
            let pts = arc(a, b, r_ring);
            if t <= level {
                p.add(egui::Shape::line(arc(a - 0.2 / segs as f32, b + 0.2 / segs as f32, r_ring), egui::Stroke::new(w_ring * 2.3, c32(eqbars::mix(glass, col, 0.16)))));
                p.add(egui::Shape::line(pts.clone(), egui::Stroke::new(w_ring * 1.5, c32(eqbars::mix(glass, col, 0.42)))));
                p.add(egui::Shape::line(pts, egui::Stroke::new(w_ring, c32(col))));
            } else {
                p.add(egui::Shape::line(pts, egui::Stroke::new(w_ring, c32(eqbars::mix(glass, col, 0.13)))));
            }
        }
        // Skalenzahlen innen am Ring
        let font = egui::FontId::proportional((rad * 0.1).clamp(8.0, 13.0));
        for &(mp, label) in &eqbars::VU_MARKS {
            let col = eqbars::mix(glass, eqbars::neon(mp), 0.75);
            p.text(at(mp, rad * 0.6), egui::Align2::CENTER_CENTER, label, font.clone(), c32(col));
        }
        // stehengebliebene Spitze
        if bars.vu_peak[m] > level + 0.01 {
            p.line_segment([at(bars.vu_peak[m], r_ring - w_ring * 0.8), at(bars.vu_peak[m], r_ring + w_ring * 0.8)], egui::Stroke::new(2.5, Color32::WHITE));
        }
        // Lichtschweif: frühere Zeigerlagen, nach hinten schwächer
        let hub = rad * 0.12;
        for k in (0..eqbars::TRAIL).rev() {
            let tp = bars.trail[m][k].min(1.04);
            let col = eqbars::mix(glass, [0.15, 0.75, 1.0], 0.5 * (1.0 - k as f32 / eqbars::TRAIL as f32));
            p.line_segment([at(tp, hub), at(tp, rad * 0.7)], egui::Stroke::new(3.0, c32(col)));
        }
        // Zeiger: Schein, türkiser Saum, weißer Kern, kurzes Gegengewicht hinter der Nabe
        let np = bars.needle[m].min(1.04);
        let tip = at(np, rad * 0.74);
        let tail = at(np, -rad * 0.16);
        p.line_segment([tail, tip], egui::Stroke::new(8.0, c32(eqbars::mix(glass, [0.2, 0.85, 1.0], 0.3))));
        p.line_segment([tail, tip], egui::Stroke::new(4.5, c32(eqbars::mix(glass, [0.3, 0.92, 1.0], 0.75))));
        p.line_segment([tail, tip], egui::Stroke::new(1.8, Color32::from_rgb(245, 255, 255)));
        // Chromnabe
        for k in 0..8 {
            let f = k as f32 / 7.0;
            p.circle_filled(c, hub * (1.0 - f * 0.85), c32(eqbars::mix([0.3, 0.33, 0.38], [0.95, 0.97, 1.0], f)));
        }
        // Kanal und Pegel in dB
        let small = egui::FontId::proportional((rad * 0.12).clamp(9.0, 15.0));
        p.text(egui::pos2(c.x, c.y - rad * 0.3), egui::Align2::CENTER_CENTER, if m == 0 { "L" } else { "R" }, small.clone(), c32([0.55, 0.85, 1.0]));
        let db = eqbars::vu_db(bars.needle[m]);
        p.text(egui::pos2(c.x, c.y + rad * 0.3), egui::Align2::CENTER_CENTER, format!("{db:+.1} dB"), egui::FontId::monospace((rad * 0.13).clamp(9.0, 16.0)), c32(eqbars::neon(level)));
        // Peak-Leuchte mit Schein
        let led = egui::pos2(c.x, c.y + rad * 0.55);
        let on = bars.flash[m];
        p.circle_filled(led, rad * 0.09, c32(eqbars::mix(glass, [1.0, 0.1, 0.08], 0.25 * on)));
        p.circle_filled(led, rad * 0.055, c32(eqbars::mix([0.18, 0.03, 0.03], [1.0, 0.2, 0.12], on)));
        p.circle_filled(led, rad * 0.025, c32(eqbars::mix([0.25, 0.05, 0.05], [1.0, 0.85, 0.8], on)));
        p.text(egui::pos2(c.x, c.y + rad * 0.7), egui::Align2::CENTER_CENTER, "PEAK", egui::FontId::proportional((rad * 0.07).clamp(7.0, 11.0)), c32(eqbars::mix([0.35, 0.1, 0.1], [1.0, 0.4, 0.35], on)));
    }
}

/// Zwei analoge VU-Meter (links/rechts): hinterleuchtete cremefarbene Skala, schwarzer Bogen mit Marken und Zahlen,
/// rote Zone ab 0 dB, schwarzer Zeiger mit Schatten aus einem Drehpunkt unter der Skala
/// `small`: halb so groß in der rechten unteren Ecke
fn paint_vu(p: &egui::Painter, r: egui::Rect, bars: &Bars, hh: f32, bottom: f32, small: bool) {
    let mw = (hh * 1.9).min(r.width() * 0.44) * if small { 0.5 } else { 1.0 };
    let mh = mw * 0.52;
    // Abstand: beide Gehäuseränder (je 3) plus Luft, sonst stehen die kleinen Instrumente ineinander
    let gap = mw * 0.06 + 10.0;
    let left = if small { r.right() - (bottom - r.bottom()).abs() - 2.0 * mw - gap - 4.0 } else { r.center().x - mw - gap * 0.5 };
    let ink = Color32::from_rgb(28, 22, 18);
    let red = Color32::from_rgb(205, 30, 22);
    for m in 0..2 {
        let face = egui::Rect::from_min_size(egui::pos2(left + m as f32 * (mw + gap), bottom - mh), egui::vec2(mw, mh));
        // Gehäuse und hinterleuchtete Skala: zur Mitte heller
        p.rect_filled(face.expand(3.0), 6.0, Color32::from_rgb(18, 16, 15));
        p.rect_filled(face, 4.0, Color32::from_rgb(196, 170, 112));
        // Licht hinter der Skala: zur Mitte kleiner werdende, stufenweise hellere Flächen ergeben einen weichen Schein
        // (deckend gemalt: halbtransparentes Helles würde hier abdunkeln statt aufhellen)
        for k in 1..=28 {
            let f = k as f32 / 28.0;
            let c = [196.0 + 52.0 * f, 170.0 + 64.0 * f, 112.0 + 70.0 * f].map(|v: f32| v as u8);
            p.rect_filled(face.shrink2(egui::vec2(mw * 0.3 * f, mh * 0.32 * f)), 6.0 + 20.0 * f, Color32::from_rgb(c[0], c[1], c[2]));
        }
        let pivot = egui::pos2(face.center().x, face.bottom() + mw * 0.12);
        let radius = mw * 0.5;
        let at = |pos: f32, rr: f32| {
            let a = (pos * 2.0 - 1.0) * eqbars::VU_SWING;
            egui::pos2(pivot.x + a.sin() * rr, pivot.y - a.cos() * rr)
        };
        // Bogen: schwarz bis 0 dB, danach dick rot
        let arc = |from: f32, to: f32, rr: f32, w: f32, c: Color32| {
            let pts: Vec<egui::Pos2> = (0..=24).map(|k| at(from + (to - from) * k as f32 / 24.0, rr)).collect();
            p.add(egui::Shape::line(pts, egui::Stroke::new(w, c)));
        };
        arc(0.0, eqbars::VU_RED, radius * 0.84, 1.2, ink);
        arc(eqbars::VU_RED, 1.0, radius * 0.845, 3.5, red);
        let font = egui::FontId::proportional((mw * 0.055).clamp(8.0, 14.0));
        for &(mp, label) in &eqbars::VU_MARKS {
            let c = if mp >= eqbars::VU_RED { red } else { ink };
            p.line_segment([at(mp, radius * 0.84), at(mp, radius * 0.93)], egui::Stroke::new(1.3, c));
            p.text(at(mp, radius * 1.02), egui::Align2::CENTER_CENTER, label, font.clone(), c);
        }
        p.text(egui::pos2(face.center().x, face.bottom() - mh * 0.28), egui::Align2::CENTER_CENTER, "VU", egui::FontId::proportional((mw * 0.08).clamp(10.0, 20.0)), ink);
        p.text(egui::pos2(face.left() + mw * 0.1, face.bottom() - mh * 0.16), egui::Align2::CENTER_CENTER, if m == 0 { "L" } else { "R" }, font.clone(), ink);
        // Zeiger mit leichtem Schatten; nur der Teil über der Skalenkante ist sichtbar
        let tip = at(bars.needle[m], radius * 0.98);
        let base_y = face.bottom() - 2.0;
        let t = (pivot.y - base_y) / (pivot.y - tip.y).max(1.0);
        let base = egui::pos2(pivot.x + (tip.x - pivot.x) * t, base_y);
        p.line_segment([base + egui::vec2(2.0, 2.0), tip + egui::vec2(2.0, 2.0)], egui::Stroke::new(1.6, Color32::from_rgba_unmultiplied(0, 0, 0, 60)));
        p.line_segment([base, tip], egui::Stroke::new(1.6, Color32::from_rgb(12, 10, 10)));
        // Abdeckung des Drehpunkts: dunkle Leiste am unteren Rand
        p.rect_filled(egui::Rect::from_min_max(egui::pos2(face.left(), face.bottom() - mh * 0.07), face.max), 2.0, Color32::from_rgb(30, 26, 22));
    }
}

pub fn style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    // Mitternachtsdunkel: fast schwarzes Nachtblau, Bedienelemente in tiefem Blau
    v.window_fill = Color32::from_rgba_unmultiplied(5, 8, 20, 228);
    v.panel_fill = v.window_fill;
    v.extreme_bg_color = Color32::from_rgb(3, 5, 12);
    v.faint_bg_color = Color32::from_rgb(12, 16, 30);
    v.window_stroke = egui::Stroke::new(1.0, Color32::from_rgba_unmultiplied(150, 182, 255, 40));
    for (w, bg) in [
        (&mut v.widgets.noninteractive, Color32::from_rgb(10, 14, 28)),
        (&mut v.widgets.inactive, Color32::from_rgb(24, 31, 54)),
        (&mut v.widgets.hovered, Color32::from_rgb(34, 44, 76)),
        (&mut v.widgets.active, Color32::from_rgb(44, 58, 100)),
        (&mut v.widgets.open, Color32::from_rgb(24, 31, 54)),
    ] {
        w.bg_fill = bg;
        w.weak_bg_fill = bg;
    }
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, Color32::from_rgb(28, 36, 60));
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(110, 145, 255, 80);
    v.selection.stroke = egui::Stroke::new(1.0, ACCENT);
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, ACCENT);
    v.slider_trailing_fill = true;
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 7.0);
        s.spacing.slider_width = 190.0;
    });
}

/// Einstellungen, die nur in einer Ansicht wirken: in der anderen ausgegraut, mit Hinweis
fn only<R>(ui: &mut egui::Ui, enabled: bool, note: &str, add: impl FnOnce(&mut egui::Ui) -> R) {
    ui.add_enabled_ui(enabled, add);
    if !enabled {
        ui.label(RichText::new(note).size(11.0).color(DIM));
    }
}

const ONLY_CLASSIC: &str = "nur in der klassischen Ansicht (T)";
const ONLY_TUNNEL: &str = "nur im Spiegeltunnel (T)";

/// Tests: KAL_TEST_OPEN=1 klappt alles auf, sonst nur die genannten Abschnitte (durch Komma getrennt)
fn test_open(name: &str) -> bool {
    std::env::var("KAL_TEST_OPEN").is_ok_and(|v| v == "1" || v.split(',').any(|n| n == name))
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(text.to_uppercase()).size(11.0).color(DIM));
}

pub fn menu(ctx: &egui::Context, s: &mut Settings, a: &mut Actions, info: &MenuInfo, presets: &mut Vec<Preset>, preset_name: &mut String) -> Option<egui::Rect> {
    let fps = info.fps;
    let music = info.music;
    let resp = egui::Window::new("Kaleidoskop")
        .anchor(egui::Align2::LEFT_BOTTOM, [16.0, -16.0])
        .auto_sized()
        .collapsible(false)
        .title_bar(false)
        .default_width(300.0)
        // Aufgeklappte Abschnitte können höher als der Bildschirm werden: dann scrollt das Menü
        .max_height((ctx.content_rect().height() - 32.0).max(120.0))
        .scroll([false, true])
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Kaleidoskop").size(22.0).italics().color(ACCENT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("{fps:.0} Bilder/s")).size(11.0).color(DIM));
                });
            });

            heading(ui, "Modus");
            ui.horizontal(|ui| {
                ui.selectable_value(&mut s.tunnel, false, "Klassisch");
                ui.selectable_value(&mut s.tunnel, true, "Spiegeltunnel (T)");
            });

            heading(ui, "Spiegel");
            let tunnel = s.tunnel;
            egui::ComboBox::from_id_salt("mirror")
                .width(270.0)
                .selected_text(s.mirror.label())
                .show_ui(ui, |ui| {
                    ui.label(RichText::new("Endloses Muster").size(11.0).color(DIM));
                    for m in &Mirror::ALL[..4] {
                        ui.selectable_value(&mut s.mirror, *m, m.label());
                    }
                    ui.separator();
                    ui.label(RichText::new(if tunnel { "Stern im Kreis · nur klassisch" } else { "Stern im Kreis" }).size(11.0).color(DIM));
                    for m in &Mirror::ALL[4..] {
                        ui.add_enabled_ui(!tunnel, |ui| {
                            ui.selectable_value(&mut s.mirror, *m, m.label());
                        });
                    }
                });
            if tunnel && Mirror::ALL[4..].contains(&s.mirror) {
                ui.label(RichText::new("Im Tunnel gilt hier: 3 Spiegel · 60°").size(11.0).color(DIM));
            }

            heading(ui, "Objektkammer");
            ui.horizontal(|ui| {
                ui.selectable_value(&mut s.chamber, Chamber::Dry, "Lose Teile");
                ui.selectable_value(&mut s.chamber, Chamber::Oil, "In Öl");
            });

            heading(ui, "Ansicht");
            ui.horizontal(|ui| {
                ui.selectable_value(&mut s.eyepiece, false, "Ganzer Bildschirm");
                ui.selectable_value(&mut s.eyepiece, true, "Guckloch");
            });

            heading(ui, "Pegelanzeige");
            ui.horizontal(|ui| {
                let current = if s.eq_bars { s.eq_style.label() } else { "Aus" };
                egui::ComboBox::from_id_salt("eq_style").selected_text(current).show_ui(ui, |ui| {
                    if ui.selectable_label(!s.eq_bars, "Aus").clicked() {
                        s.eq_bars = false;
                    }
                    for st in EqStyle::ALL {
                        if ui.selectable_label(s.eq_bars && s.eq_style == st, st.label()).clicked() {
                            s.eq_bars = true;
                            s.eq_style = st;
                        }
                    }
                });
                ui.label(RichText::new("B wechselt · nur bei Musik").size(11.0).color(DIM));
            });

            heading(ui, "Drehen");
            ui.checkbox(&mut s.auto_rotate, "Automatisch drehen");
            if ui.add(egui::Slider::new(&mut s.speed, -0.8..=0.8).text("Tempo").fixed_decimals(2)).changed() {
                s.auto_rotate = true;
            }
            ui.add(egui::Slider::new(&mut s.liveliness, 0.4..=2.5).text("Lebhaftigkeit").fixed_decimals(1));

            heading(ui, "Bild");
            ui.add(egui::Slider::new(&mut s.size, 0.012..=1.2).logarithmic(true).text("Bildgröße").fixed_decimals(2));
            ui.add(egui::Slider::new(&mut s.reflectance, 0.82..=1.0).text("Spiegelgüte").fixed_decimals(3));
            let kind = if s.reflectance >= 0.92 { "Oberflächenspiegel" } else { "Glasspiegel, hinten belegt" };
            ui.label(RichText::new(format!("{:.1} % je Spiegelung · {kind}", s.reflectance * 100.0)).size(11.0).color(DIM));

            egui::CollapsingHeader::new("Raum (3D)").default_open(test_open("Raum (3D)")).show(ui, |ui| {
                ui.checkbox(&mut s.eye_drift, "Blick schwebt");
                ui.checkbox(&mut s.mouse_look, "Maus neigt den Blick");
                only(ui, !s.tunnel, ONLY_CLASSIC, |ui| {
                    ui.add(egui::Slider::new(&mut s.depth, 0.0..=3.0).text("Raumtiefe").fixed_decimals(2));
                });
                only(ui, s.tunnel, ONLY_TUNNEL, |ui| {
                    ui.add(egui::Slider::new(&mut s.fly_speed, 0.0..=3.0).text("Fluggeschwindigkeit").fixed_decimals(2));
                    ui.add(egui::Slider::new(&mut s.dof, 0.0..=2.5).text("Schärfentiefe").fixed_decimals(2));
                });
            });

            egui::CollapsingHeader::new("Musik").default_open(test_open("Musik")).show(ui, |ui| {
                ui.checkbox(&mut s.music, "Auf Musik reagieren");
                if cfg!(target_os = "android") {
                    // Android lässt Apps die Wiedergabe anderer Apps nicht mithören
                    s.music_source = Source::Microphone;
                    ui.label(RichText::new("Quelle: Mikrofon").size(11.0).color(DIM));
                } else {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Quelle").size(11.0).color(DIM));
                        ui.selectable_value(&mut s.music_source, Source::Playback, "Wiedergabe");
                        ui.selectable_value(&mut s.music_source, Source::Microphone, "Mikrofon");
                    });
                }
                ui.add(egui::Slider::new(&mut s.music_sens, 0.3..=2.5).text("Empfindlichkeit").fixed_decimals(2));
                ui.add_enabled_ui(s.eq_bars, |ui| {
                    ui.add(egui::Slider::new(&mut s.eq_height, 0.1..=0.5).text("Höhe").fixed_decimals(2));
                });
                let bar = |ui: &mut egui::Ui, name: &str, v: f32| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(name).size(11.0).color(DIM));
                        ui.add(egui::ProgressBar::new(v).desired_width(170.0).desired_height(8.0));
                    });
                };
                bar(ui, "Bässe  ", music.bass);
                bar(ui, "Mitten ", music.mid);
                bar(ui, "Höhen  ", music.high);
                if s.music && !music.active {
                    ui.label(RichText::new("Gerade kommt kein Ton an").size(11.0).color(DIM));
                } else if s.music && music.bpm > 0.0 {
                    ui.label(RichText::new(format!("Takt: {:.0} Schläge/min", music.bpm)).size(11.0).color(DIM));
                }

                if !s.beat_rot {
                    ui.label(RichText::new("Klassisch: jeder Bass-Schlag gibt der Kammer einen Dreh").size(11.0).color(DIM));
                }
                let tunnel = s.tunnel;
                let dark = s.tunnel_dark;
                only(ui, tunnel, ONLY_TUNNEL, |ui| {
                    ui.add(egui::Slider::new(&mut s.dance, 0.0..=2.0).text("Steine tanzen").fixed_decimals(2));
                    if !dark {
                        ui.label(RichText::new("Aufblitzen beim Tanzen nur im dunklen Tunnel").size(11.0).color(DIM));
                    }

                    ui.add_space(4.0);
                    ui.label(RichText::new("LICHTSPUREN").size(11.0).color(DIM));
                    ui.add_enabled_ui(dark, |ui| {
                        ui.add(egui::Slider::new(&mut s.trails, 0.0..=2.5).text("Stärke").fixed_decimals(2));
                        ui.add(egui::Slider::new(&mut s.trail_len, 0.2..=3.0).text("Länge").fixed_decimals(2));
                        ui.add(egui::Slider::new(&mut s.trail_base, 0.0..=1.0).text("Grundspur").fixed_decimals(2));
                    });
                    ui.label(RichText::new("Grundspur: Streifen auch ohne Musik · nur im dunklen Tunnel").size(11.0).color(DIM));

                    ui.add_space(4.0);
                    ui.label(RichText::new("FARBTHEMA NACH LAUTSTÄRKE").size(11.0).color(DIM));
                    ui.add(egui::Slider::new(&mut s.theme, 0.0..=1.0).text("Stärke").fixed_decimals(2));
                    ui.horizontal(|ui| {
                        ui.label("Leise");
                        ui.color_edit_button_rgb(&mut s.theme_cool);
                        ui.label("Laut");
                        ui.color_edit_button_rgb(&mut s.theme_hot);
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (name, cool, hot) in THEMES {
                            if ui.small_button(name).clicked() {
                                s.theme_cool = cool;
                                s.theme_hot = hot;
                            }
                        }
                    });
                    bar(ui, "Lautheit", music.loud);
                });
            });

            egui::CollapsingHeader::new("Musik-Effekte").default_open(test_open("Musik-Effekte")).show(ui, |ui| {
                let tunnel = s.tunnel;
                ui.add_enabled_ui(s.music, |ui| music_effects(ui, s, &music, tunnel));
                if !s.music {
                    ui.label(RichText::new("erst „Auf Musik reagieren“ einschalten").size(11.0).color(DIM));
                }
            });

            if cfg!(target_os = "android") {
                egui::CollapsingHeader::new("Neigen").default_open(test_open("Neigen")).show(ui, |ui| {
                    ui.checkbox(&mut s.tilt_on, "Gerät neigen lenkt mit");
                    ui.add_enabled_ui(s.tilt_on, |ui| {
                        ui.add(egui::Slider::new(&mut s.tilt_strength, 0.0..=1.0).text("Stärke").fixed_decimals(2));
                    });
                    ui.label(RichText::new("Klassisch: Teile fallen nach unten · Tunnel: Blick folgt").size(11.0).color(DIM));
                });
            }

            egui::CollapsingHeader::new("Voreinstellungen").default_open(test_open("Voreinstellungen")).show(ui, |ui| {
                let apply = apply_preset;
                ui.horizontal_wrapped(|ui| {
                    for p in builtin_presets() {
                        if ui.button(&p.name).clicked() {
                            apply(s, &p.settings);
                        }
                    }
                });
                if !presets.is_empty() {
                    ui.label(RichText::new("EIGENE").size(11.0).color(DIM));
                    let mut remove = None;
                    for (i, p) in presets.iter().enumerate() {
                        ui.horizontal(|ui| {
                            if ui.button(&p.name).clicked() {
                                apply(s, &p.settings);
                            }
                            if ui.small_button("✖").on_hover_text("löschen").clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove {
                        presets.remove(i);
                        a.presets_changed = true;
                    }
                }
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(preset_name).hint_text("Name").desired_width(150.0));
                    let name = preset_name.trim().to_string();
                    if ui.add_enabled(!name.is_empty(), egui::Button::new("Speichern")).clicked() {
                        // Gleicher Name: überschreiben
                        presets.retain(|p| p.name != name);
                        presets.push(Preset { name, settings: s.clone() });
                        preset_name.clear();
                        a.presets_changed = true;
                    }
                });
            });

            if !cfg!(target_os = "android") {
                egui::CollapsingHeader::new("Aufnahme").default_open(test_open("Aufnahme")).show(ui, |ui| {
                    ui.add_enabled_ui(info.can_record && !info.recording, |ui| {
                        ui.add(egui::Slider::new(&mut s.record_secs, 5.0..=300.0).text("Sekunden").fixed_decimals(0).logarithmic(true));
                        a.record |= ui.button("● Video aufnehmen (R)").clicked();
                    });
                    let note = if !info.can_record {
                        "Diese Grafikkarte erlaubt kein Zurücklesen des Bildes"
                    } else if info.record_msg.is_empty() {
                        "MP4 mit Ton in den Video-Ordner · Menü ist nicht im Film"
                    } else {
                        &info.record_msg
                    };
                    ui.label(RichText::new(note).size(11.0).color(DIM));
                });
            }

            egui::CollapsingHeader::new("Licht").default_open(test_open("Licht")).show(ui, |ui| {
                ui.add(egui::Slider::new(&mut s.exposure, -2.0..=2.0).text("Helligkeit").fixed_decimals(1));
                ui.add(egui::Slider::new(&mut s.hotspot, 0.0..=4.0).text("Lichtkern").fixed_decimals(1));
                ui.add(egui::Slider::new(&mut s.warmth, 0.0..=1.0).text("Lichtfarbe").fixed_decimals(2));
                ui.label(RichText::new("0 = Tageslicht, 1 = Glühlampe").size(11.0).color(DIM));
                ui.add(egui::Slider::new(&mut s.glow, 0.0..=0.3).text("Leuchten").fixed_decimals(2));
                ui.add_space(4.0);
                // Immer OLED-Darstellung mit voller Farbkraft; einstellbar bleiben nur Schwarzwert und Feinheiten
                ui.add(egui::Slider::new(&mut s.oled_black, 0.0..=1.0).text("Schwarz").fixed_decimals(2));
                if !cfg!(target_os = "android") {
                    ui.add(egui::Slider::new(&mut s.boost_contrast, 0.0..=1.0).text("Kontrast").fixed_decimals(2));
                    ui.add(egui::Slider::new(&mut s.boost_glow, 0.0..=1.0).text("Leuchten").fixed_decimals(2));
                }
            });

            egui::CollapsingHeader::new("Teile").default_open(test_open("Teile")).show(ui, |ui| {
                ui.add(egui::Slider::new(&mut s.fill, 0.3..=1.2).text("Füllmenge").fixed_decimals(2));
                for k in Kind::ALL {
                    ui.checkbox(&mut s.kinds[k.index()], k.label());
                }
                ui.label(RichText::new("Änderungen wirken sofort · „Neu befüllen“ mischt alles neu").size(11.0).color(DIM));
            });

            egui::CollapsingHeader::new("Qualität").default_open(test_open("Qualität")).show(ui, |ui| {
                only(ui, !s.tunnel, ONLY_CLASSIC, |ui| {
                    ui.checkbox(&mut s.antialias, "Kantenglättung (4-fach)");
                    ui.checkbox(&mut s.motion_blur, "Bewegungsunschärfe");
                });
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                a.shake |= ui.button("Schütteln (S)").clicked();
                a.refill |= ui.button("Neu befüllen (N)").clicked();
                a.party |= ui.button("Party (P)").clicked();
                if !cfg!(target_os = "android") {
                    a.fullscreen |= ui.button("Vollbild (F)").clicked();
                    a.quit |= ui.button("Beenden (Q)").clicked();
                }
            });

            // Auf Standard zurücksetzen, mit Rückfrage; die aktuelle Ansicht bleibt
            let confirm = egui::Id::unique("reset_confirm");
            let asking: bool = ui.data(|d| d.get_temp(confirm).unwrap_or(false));
            if !asking {
                if ui.button("Auf Standard zurücksetzen").clicked() {
                    ui.data_mut(|d| d.insert_temp(confirm, true));
                }
            } else {
                ui.label(RichText::new("Alle Einstellungen auf Standard zurücksetzen? Die Ansicht bleibt.").size(12.0));
                ui.horizontal(|ui| {
                    if ui.button("Ja, zurücksetzen").clicked() {
                        let (tunnel, dark) = (s.tunnel, s.tunnel_dark);
                        *s = Settings::default();
                        s.tunnel = tunnel;
                        s.tunnel_dark = dark;
                        ui.data_mut(|d| d.insert_temp(confirm, false));
                    }
                    if ui.button("Abbrechen").clicked() {
                        ui.data_mut(|d| d.insert_temp(confirm, false));
                    }
                });
            }
            ui.label(
                RichText::new(format!("{} · Version {}", if cfg!(target_os = "android") { "Wischen: drehen · Tippen: Menü einblenden" } else { "T: Tunnel/Klassisch · Ziehen oder Mausrad: drehen · Leertaste: Auto · Pfeiltasten: drehen · M: Spiegel · P: Party · B: Equalizer · R: Video · E: Guckloch · O: Öl · S: schütteln · N: neu · +/− oder Strg+Mausrad: zoomen · H: Menü" }, crate::VERSION))
                    .size(11.0)
                    .color(DIM),
            );
        });
    resp.map(|r| r.response.rect)
}

/// Voreinstellung anwenden. Musikquelle, Aufnahmelänge und Neigen sind Sache des Geräts, nicht der Stimmung: sie bleiben
pub fn apply_preset(s: &mut Settings, p: &Settings) {
    let (music, src, secs, tilt, tilt_k) = (s.music, s.music_source, s.record_secs, s.tilt_on, s.tilt_strength);
    let (party, party_secs, shake) = (s.party_on, s.party_secs, s.shake_sens);
    let (jolt, jolt_k) = (s.jolt_on, s.jolt_strength);
    // Bildschirm und Blitz-Verträglichkeit gehören auch zum Gerät bzw. zum Zuschauer
    let (flash, soft, oled, black, vivid) = (s.flash_strength, s.flash_soft, s.oled_on, s.oled_black, s.oled_vivid);
    let (contrast, boost_glow) = (s.boost_contrast, s.boost_glow);
    let (eq_bars, eq_style, eq_height) = (s.eq_bars, s.eq_style, s.eq_height);
    *s = p.clone();
    s.flash_strength = flash;
    s.flash_soft = soft;
    s.oled_on = oled;
    s.oled_black = black;
    s.oled_vivid = vivid;
    s.boost_contrast = contrast;
    s.boost_glow = boost_glow;
    s.eq_bars = eq_bars;
    s.eq_style = eq_style;
    s.eq_height = eq_height;
    s.music = music;
    s.music_source = src;
    s.record_secs = secs;
    s.tilt_on = tilt;
    s.tilt_strength = tilt_k;
    s.party_on = party;
    s.party_secs = party_secs;
    s.shake_sens = shake;
    s.jolt_on = jolt;
    s.jolt_strength = jolt_k;
}

/// Equalizer, Takt-Drehung, Drop, Spiegelwechsel, Stereo und Takt-Flug
fn music_effects(ui: &mut egui::Ui, s: &mut Settings, music: &Levels, tunnel: bool) {
    ui.label(RichText::new("EQUALIZER-STEINE").size(11.0).color(DIM));
    only(ui, tunnel, ONLY_TUNNEL, |ui| {
        ui.checkbox(&mut s.eq_on, "Jeder Stein hört sein Frequenzband");
        ui.add_enabled_ui(s.eq_on, |ui| {
            ui.add(egui::Slider::new(&mut s.eq_strength, 0.0..=2.5).text("Stärke").fixed_decimals(2));
            ui.add(egui::Slider::new(&mut s.eq_bands, 8..=32).text("Bänder"));
            ui.add(egui::Slider::new(&mut s.eq_curve, 0.5..=3.0).text("Schärfe").fixed_decimals(2));
            ui.horizontal(|ui| {
                ui.label(RichText::new("Verteilt nach").size(11.0).color(DIM));
                ui.selectable_value(&mut s.eq_by_color, false, "Größe");
                ui.selectable_value(&mut s.eq_by_color, true, "Farbe");
            });
            ui.label(RichText::new(if s.eq_by_color { "rot = Bass … violett = Höhen" } else { "große Steine = Bass, kleine = Höhen" }).size(11.0).color(DIM));
            spectrum(ui, s, music, 250.0, 28.0);
            ui.label(RichText::new("FREQUENZGRUPPEN").size(11.0).color(DIM));
            for (g, (name, range, _, _)) in EQ_GROUP_INFO.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut s.eq_groups[g], *name);
                    ui.label(RichText::new(*range).size(11.0).color(DIM));
                });
                if s.eq_groups[g] {
                    ui.add(egui::Slider::new(&mut s.eq_group_gain[g], 0.0..=2.5).text("Anteil").fixed_decimals(2));
                }
            }
            ui.checkbox(&mut s.eq_spread, "Gewählte Gruppen auf alle Steine verteilen");
            ui.label(RichText::new(if s.eq_spread { "alle Steine tanzen nur zu den gewählten Gruppen" } else { "Steine ausgeschalteter Gruppen bleiben ruhig" }).size(11.0).color(DIM));
        });
    });

    ui.add_space(4.0);
    ui.label(RichText::new("LICHTBLITZE").size(11.0).color(DIM));
    only(ui, tunnel, ONLY_TUNNEL, |ui| {
        ui.add(egui::Slider::new(&mut s.flash_strength, 0.0..=1.5).text("Stärke").fixed_decimals(2));
        ui.add(egui::Slider::new(&mut s.flash_soft, 0.0..=1.0).text("Weichheit").fixed_decimals(2));
        ui.label(RichText::new("Aufblitzen auf Schläge und Drops · 0 = keine Blitze").size(11.0).color(DIM));
    });

    ui.add_space(4.0);
    ui.label(RichText::new("DREHUNG IM TAKT").size(11.0).color(DIM));
    ui.checkbox(&mut s.beat_rot, "Drehung folgt dem Takt");
    ui.add_enabled_ui(s.beat_rot, |ui| {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut s.beat_rot_style, RotStyle::Musical, "Musikalisch");
            ui.selectable_value(&mut s.beat_rot_style, RotStyle::Smooth, "Gleitend");
            ui.selectable_value(&mut s.beat_rot_style, RotStyle::Ratchet, "Ruckweise");
            ui.selectable_value(&mut s.beat_rot_style, RotStyle::Swing, "Hin und her");
        });
        ui.add(egui::Slider::new(&mut s.beat_rot_deg, 2.0..=60.0).text("Grad je Schlag").fixed_decimals(0));
        if s.beat_rot_style == RotStyle::Musical {
            ui.add(egui::Slider::new(&mut s.rot_accent, 0.0..=1.0).text("Akzente").fixed_decimals(2));
            ui.add(egui::Slider::new(&mut s.rot_spring, 0.0..=1.0).text("Federung").fixed_decimals(2));
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Richtung wechseln").size(11.0).color(DIM));
                ui.selectable_value(&mut s.rot_flip, RotFlip::Never, "nie");
                ui.selectable_value(&mut s.rot_flip, RotFlip::Every8, "alle 8");
                ui.selectable_value(&mut s.rot_flip, RotFlip::Every16, "alle 16");
                ui.selectable_value(&mut s.rot_flip, RotFlip::OnDrop, "beim Drop");
            });
        }
        if matches!(s.beat_rot_style, RotStyle::Musical | RotStyle::Smooth) {
            ui.add(egui::Slider::new(&mut s.rot_breath, 0.0..=1.0).text("Atmen mit der Lautstärke").fixed_decimals(2));
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Jeder").size(11.0).color(DIM));
            for d in [1u32, 2, 4] {
                ui.selectable_value(&mut s.beat_rot_div, d, format!("{d}."));
            }
            ui.label(RichText::new("Schlag").size(11.0).color(DIM));
        });
        ui.label(RichText::new("Richtung und Grundtempo: „Drehen · Tempo“").size(11.0).color(DIM));
    });

    ui.add_space(4.0);
    ui.label(RichText::new("DROP (PLÖTZLICH LAUT)").size(11.0).color(DIM));
    ui.checkbox(&mut s.drop_on, "Auf Drops reagieren");
    ui.add_enabled_ui(s.drop_on, |ui| {
        only(ui, tunnel, ONLY_TUNNEL, |ui| {
            ui.add(egui::Slider::new(&mut s.drop_flash, 0.0..=2.5).text("Lichtblitz").fixed_decimals(2));
        });
        ui.checkbox(&mut s.drop_scatter, "Teile auseinanderwirbeln");
        ui.checkbox(&mut s.drop_refill, "Neu befüllen");
    });
    if music.drop {
        ui.label(RichText::new("DROP!").size(11.0).color(ACCENT));
    }

    ui.add_space(4.0);
    ui.label(RichText::new("SPIEGEL WECHSELN").size(11.0).color(DIM));
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut s.auto_mirror, AutoMirror::Off, "Nie");
        ui.add_enabled_ui(s.drop_on, |ui| ui.selectable_value(&mut s.auto_mirror, AutoMirror::OnDrop, "Beim Drop"));
        ui.selectable_value(&mut s.auto_mirror, AutoMirror::Every16, "Alle 16 Schläge");
        ui.selectable_value(&mut s.auto_mirror, AutoMirror::Every32, "Alle 32");
    });

    ui.add_space(4.0);
    ui.label(RichText::new("STEREO").size(11.0).color(DIM));
    let stereo_ok = s.music_source == Source::Playback;
    only(ui, tunnel, ONLY_TUNNEL, |ui| {
        ui.add_enabled_ui(stereo_ok, |ui| {
            ui.checkbox(&mut s.stereo_on, "Links/rechts getrennt leuchten");
            ui.add_enabled_ui(s.stereo_on, |ui| {
                ui.add(egui::Slider::new(&mut s.stereo_strength, 0.0..=1.0).text("Stärke").fixed_decimals(2));
            });
        });
        if !stereo_ok {
            ui.label(RichText::new("nur bei Quelle „Wiedergabe“ (Mikrofon ist mono)").size(11.0).color(DIM));
        } else {
            ui.horizontal(|ui| {
                ui.label(RichText::new("L").size(11.0).color(DIM));
                ui.add(egui::ProgressBar::new(music.left.clamp(0.0, 1.0)).desired_width(105.0).desired_height(8.0));
                ui.label(RichText::new("R").size(11.0).color(DIM));
                ui.add(egui::ProgressBar::new(music.right.clamp(0.0, 1.0)).desired_width(105.0).desired_height(8.0));
            });
        }
    });

    ui.add_space(4.0);
    ui.label(RichText::new("PARTY").size(11.0).color(DIM));
    ui.add(egui::Slider::new(&mut s.party_secs, 3.0..=20.0).text("Dauer (s)").fixed_decimals(0));
    ui.label(RichText::new("P startet sie · auf dem Handy: schütteln").size(11.0).color(DIM));

    ui.add_space(4.0);
    ui.label(RichText::new("FLUG IM TAKT").size(11.0).color(DIM));
    only(ui, tunnel, ONLY_TUNNEL, |ui| {
        ui.checkbox(&mut s.tempo_flight, "Fluggeschwindigkeit nach Tempo");
        ui.add_enabled_ui(s.tempo_flight, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Ein Spiegelabschnitt je").size(11.0).color(DIM));
                for b in [16u32, 32, 64] {
                    ui.selectable_value(&mut s.tempo_beats, b, format!("{b}"));
                }
                ui.label(RichText::new("Schläge").size(11.0).color(DIM));
            });
        });
    });
}

/// Kleines Spektrum: je Equalizer-Band ein Balken, ausgeschaltete Frequenzgruppen grau.
/// Ohne „verteilen“ zeigt es das ganze Spektrum, mit „verteilen“ nur die gewählten Gruppen.
pub fn spectrum(ui: &mut egui::Ui, s: &Settings, music: &Levels, width: f32, height: f32) {
    let group_of = |bin: usize| EQ_GROUP_INFO.iter().position(|g| bin >= g.2 && bin < g.3).unwrap_or(0);
    let bins: Vec<usize> = (0..crate::audio::SPEC).filter(|&b| !s.eq_spread || s.eq_groups[group_of(b)]).collect();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    if bins.is_empty() {
        return;
    }
    let n = (s.eq_bands as usize).clamp(1, bins.len());
    let w = rect.width() / n as f32;
    for i in 0..n {
        let a = i * bins.len() / n;
        let b = ((i + 1) * bins.len() / n).max(a + 1);
        let on = bins[a..b].iter().any(|&k| s.eq_groups[group_of(k)]);
        let v = bins[a..b].iter().map(|&k| music.spectrum[k]).fold(0.0f32, f32::max).clamp(0.0, 1.0);
        let h = (v * rect.height()).max(2.0);
        let r = egui::Rect::from_min_max(egui::pos2(rect.left() + i as f32 * w + 1.0, rect.bottom() - h), egui::pos2(rect.left() + (i + 1) as f32 * w - 1.0, rect.bottom()));
        let hue = bins[a] as f32 / crate::audio::SPEC as f32 * 0.8;
        let color: Color32 = if on { egui::ecolor::Hsva::new(hue, 0.8, 0.95, 1.0).into() } else { Color32::from_gray(70) };
        ui.painter().rect_filled(r, 1.0, color);
    }
}
