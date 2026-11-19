//! Touch-Menü im Stil von Android (Material 3): ein Blatt, das von unten hereinfährt (quer: von rechts),
//! mit großen Zeilen, Schaltern, breiten Schiebereglern und Unterseiten statt aufklappender Abschnitte.
//! Ein schwebender Knopf unten rechts öffnet es; Antippen daneben, Wischen nach unten oder „Zurück“ schließt es.

use std::ops::RangeInclusive;
use std::sync::Arc;

use egui::{pos2, vec2, Color32, CornerRadius, FontId, Galley, Id, Rect, Sense, Stroke, Vec2};

use crate::audio::Source;
use crate::pieces::Kind;
use crate::settings::{builtin_presets, AutoMirror, Chamber, EqStyle, Mirror, Preset, RotFlip, RotStyle, Settings, EQ_GROUP_INFO, THEMES};
use crate::ui::{apply_preset, Actions, MenuInfo};

// Dunkles Material-3-Farbschema, passend zum Desktop-Menü
// Mitternachtsdunkel: tiefes Nachtblau, Akzent in kühlem Mondlicht-Blau
const PRIMARY: Color32 = Color32::from_rgb(0xA9, 0xC2, 0xFF);
const ON_PRIMARY: Color32 = Color32::from_rgb(0x0B, 0x22, 0x55);
const PRIMARY_CONTAINER: Color32 = Color32::from_rgb(0x1F, 0x35, 0x6E);
const ON_PRIMARY_CONTAINER: Color32 = Color32::from_rgb(0xD8, 0xE2, 0xFF);
const SECONDARY_CONTAINER: Color32 = Color32::from_rgb(0x22, 0x2B, 0x47);
const ON_SECONDARY_CONTAINER: Color32 = Color32::from_rgb(0xD9, 0xE0, 0xF7);
const SURFACE: Color32 = Color32::from_rgba_premultiplied(0x06, 0x09, 0x14, 0xF6);
const SURFACE_HIGHEST: Color32 = Color32::from_rgb(0x1D, 0x23, 0x36);
const ON_SURFACE: Color32 = Color32::from_rgb(0xE1, 0xE5, 0xF2);
const ON_SURFACE_VAR: Color32 = Color32::from_rgb(0xB9, 0xC0, 0xD4);
const OUTLINE: Color32 = Color32::from_rgb(0x7C, 0x85, 0x9E);

/// Seitenrand der Zeilen
const PAD: f32 = 20.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Page {
    Home,
    Mirror,
    Motion,
    Picture,
    Music,
    Equalizer,
    Beat,
    Light,
    Screen,
    Pieces,
    Tilt,
    Presets,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Page::Home => "Kaleidoskop",
            Page::Mirror => "Spiegel & Ansicht",
            Page::Motion => "Drehen",
            Page::Picture => "Bild & Raum",
            Page::Music => "Musik",
            Page::Equalizer => "Equalizer-Steine",
            Page::Beat => "Takt & Drop",
            Page::Light => "Licht",
            Page::Screen => "Bildschirm",
            Page::Pieces => "Teile",
            Page::Tilt => "Neigen & Schütteln",
            Page::Presets => "Voreinstellungen",
        }
    }

    fn from_name(n: &str) -> Page {
        [Page::Mirror, Page::Motion, Page::Picture, Page::Music, Page::Equalizer, Page::Beat, Page::Light, Page::Screen, Page::Pieces, Page::Tilt, Page::Presets]
            .into_iter()
            .find(|p| p.title().eq_ignore_ascii_case(n) || format!("{p:?}").eq_ignore_ascii_case(n))
            .unwrap_or(Page::Home)
    }
}

pub struct TouchMenu {
    open: bool,
    page: Page,
    /// Fortschritt des Hereinfahrens (0 = zu, 1 = offen)
    anim: f32,
    confirm_reset: bool,
    /// Zuletzt angewendete Voreinstellung und wann (für die Bestätigung)
    applied: Option<(String, f64)>,
    /// Wischen am Kopf des Blatts nach unten
    header_drag: f32,
}

impl TouchMenu {
    pub fn new() -> TouchMenu {
        // Tests: KAL_TEST_PAGE=Musik öffnet das Menü gleich auf dieser Seite
        let test = std::env::var("KAL_TEST_PAGE").ok();
        TouchMenu {
            open: test.is_some(),
            page: test.as_deref().map(Page::from_name).unwrap_or(Page::Home),
            anim: if test.is_some() { 1.0 } else { 0.0 },
            confirm_reset: false,
            applied: None,
            header_drag: 0.0,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// „Zurück“: eine Seite zurück oder das Menü schließen. Gibt zurück, ob die Taste gebraucht wurde.
    pub fn back(&mut self) -> bool {
        if !self.open {
            return false;
        }
        if self.page != Page::Home {
            self.page = Page::Home;
        } else {
            self.open = false;
        }
        true
    }

    /// Menü zeichnen. `fab`: der Knopf zum Öffnen soll sichtbar sein. Gibt die belegte Fläche zurück.
    pub fn show(&mut self, ctx: &egui::Context, s: &mut Settings, a: &mut Actions, info: &MenuInfo, presets: &mut Vec<Preset>, fab: bool) -> Option<Rect> {
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        let target = if self.open { 1.0 } else { 0.0 };
        self.anim += (target - self.anim) * (1.0 - (-dt * 14.0).exp());
        if (self.anim - target).abs() < 0.003 {
            self.anim = target;
        }
        let screen = ctx.content_rect();
        let portrait = screen.height() >= screen.width();
        let full = if portrait {
            let h = (screen.height() * 0.62).min(screen.height() - 40.0);
            let w = screen.width().min(640.0);
            Rect::from_min_size(pos2(screen.center().x - w / 2.0, screen.bottom() - h), vec2(w, h))
        } else {
            let w = (screen.width() * 0.45).clamp(320.0, 440.0);
            Rect::from_min_size(pos2(screen.right() - w, screen.top()), vec2(w, screen.height()))
        };
        let off = if portrait { vec2(0.0, (1.0 - self.anim) * full.height()) } else { vec2((1.0 - self.anim) * full.width(), 0.0) };
        let rect = full.translate(off);
        let mut used = None;

        // Antippen neben dem Blatt schließt es
        if self.open && self.anim > 0.9 {
            let tap = ctx.input(|i| if i.pointer.primary_clicked() { i.pointer.interact_pos() } else { None });
            if tap.is_some_and(|p| !rect.contains(p)) {
                self.open = false;
            }
        }

        // Schwebender Knopf unten rechts
        let fab_t = ctx.animate_bool_with_time(Id::unique("touch_fab"), fab && !self.open && self.anim < 0.01, 0.25);
        if fab_t > 0.0 {
            let size = 56.0;
            let inset = if portrait { 40.0 } else { 24.0 };
            let fr = Rect::from_min_size(screen.right_bottom() - vec2(24.0 + size, inset + size), vec2(size, size));
            egui::Area::new(Id::unique("touch_fab_area")).fixed_pos(fr.min).order(egui::Order::Foreground).show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
                let p = ui.painter();
                p.add(egui::epaint::Shadow { offset: [0, 3], blur: 10, spread: 0, color: Color32::from_black_alpha((90.0 * fab_t) as u8) }.as_shape(r, 16.0));
                p.rect_filled(r, 16.0, PRIMARY_CONTAINER.gamma_multiply(fab_t));
                if resp.is_pointer_button_down_on() {
                    p.rect_filled(r, 16.0, ON_PRIMARY_CONTAINER.gamma_multiply(0.12 * fab_t));
                }
                tune_icon(p, r.center(), ON_PRIMARY_CONTAINER.gamma_multiply(fab_t));
                if resp.clicked() && fab_t > 0.5 {
                    self.open = true;
                    self.page = Page::Home;
                    self.confirm_reset = false;
                }
                used = Some(r);
            });
        }
        if self.anim <= 0.0 {
            return used;
        }

        let radius = if portrait {
            CornerRadius { nw: 28, ne: 28, sw: 0, se: 0 }
        } else {
            CornerRadius { nw: 28, ne: 0, sw: 28, se: 0 }
        };
        egui::Area::new(Id::unique("touch_sheet")).fixed_pos(rect.min).order(egui::Order::Foreground).constrain(false).show(ctx, |ui| {
            ui.set_min_size(rect.size());
            ui.set_max_size(rect.size());
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let p = ui.painter();
            p.add(egui::epaint::Shadow { offset: [0, -2], blur: 24, spread: 0, color: Color32::from_black_alpha(110) }.as_shape(rect, radius));
            p.rect_filled(rect, radius, SURFACE);

            // Kopf: Griff, Zurück-Pfeil, Titel, Schließen; nach unten wischen schließt
            let w = rect.width();
            let head_h = if portrait { 76.0 } else { 64.0 };
            let (head, head_resp) = ui.allocate_exact_size(vec2(w, head_h), Sense::drag());
            if head_resp.dragged() {
                self.header_drag += if portrait { head_resp.drag_delta().y } else { head_resp.drag_delta().x };
            }
            if head_resp.drag_stopped() {
                if self.header_drag > 60.0 {
                    self.open = false;
                }
                self.header_drag = 0.0;
            }
            if portrait {
                ui.painter().rect_filled(Rect::from_center_size(pos2(head.center().x, head.top() + 12.0), vec2(32.0, 4.0)), 2.0, OUTLINE);
            }
            let row_y = head.bottom() - 32.0;
            let mut title_x = head.left() + PAD + 4.0;
            if self.page != Page::Home {
                let br = Rect::from_center_size(pos2(head.left() + PAD + 16.0, row_y), vec2(48.0, 48.0));
                let bresp = ui.interact(br, Id::unique("touch_back"), Sense::click());
                if bresp.is_pointer_button_down_on() {
                    ui.painter().circle_filled(br.center(), 22.0, ON_SURFACE.gamma_multiply(0.12));
                }
                arrow_back(ui.painter(), br.center(), ON_SURFACE);
                if bresp.clicked() {
                    self.page = Page::Home;
                    self.confirm_reset = false;
                }
                title_x = br.right() + 6.0;
            }
            ui.painter().text(pos2(title_x, row_y), egui::Align2::LEFT_CENTER, self.page.title(), FontId::proportional(22.0), ON_SURFACE);
            let cr = Rect::from_center_size(pos2(head.right() - PAD - 12.0, row_y), vec2(48.0, 48.0));
            let cresp = ui.interact(cr, Id::unique("touch_close"), Sense::click());
            if cresp.is_pointer_button_down_on() {
                ui.painter().circle_filled(cr.center(), 22.0, ON_SURFACE.gamma_multiply(0.12));
            }
            cross(ui.painter(), cr.center(), 7.0, ON_SURFACE);
            if cresp.clicked() {
                self.open = false;
            }

            let page = self.page;
            egui::ScrollArea::vertical()
                .id_salt(("touch_page", page))
                .auto_shrink([false, false])
                .max_height(rect.height() - head_h)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    ui.set_width(w);
                    match page {
                        Page::Home => self.page_home(ui, s, a, info, presets),
                        Page::Mirror => page_mirror(ui, s),
                        Page::Motion => page_motion(ui, s),
                        Page::Picture => page_picture(ui, s),
                        Page::Music => page_music(ui, s, info),
                        Page::Equalizer => page_equalizer(ui, s, info),
                        Page::Beat => page_beat(ui, s, info),
                        Page::Light => page_light(ui, s),
                        Page::Screen => page_screen(ui, s),
                        Page::Pieces => page_pieces(ui, s),
                        Page::Tilt => page_tilt(ui, s, a),
                        Page::Presets => self.page_presets(ui, s, presets, a),
                    }
                    ui.add_space(if portrait { 40.0 } else { 24.0 });
                });
        });
        Some(rect)
    }

    fn page_home(&mut self, ui: &mut egui::Ui, s: &mut Settings, a: &mut Actions, info: &MenuInfo, presets: &[Preset]) {
        ui.add_space(4.0);
        segmented(ui, &[("Klassisch", false), ("Spiegeltunnel", true)], &mut s.tunnel);
        ui.add_space(12.0);
        match button_row(ui, &["Schütteln", "Neu befüllen", "Party!"]) {
            Some(0) => a.shake = true,
            Some(1) => a.refill = true,
            Some(2) => a.party = true,
            _ => {}
        }
        ui.add_space(8.0);
        let m = info.music;
        let src = if cfg!(target_os = "android") || s.music_source == Source::Microphone { "Mikrofon" } else { "Wiedergabe" };
        let sub = if !s.music {
            format!("Aus · Quelle: {src}")
        } else if !m.active {
            format!("{src} · gerade kommt kein Ton an")
        } else if m.bpm > 0.0 {
            format!("{src} · {:.0} Schläge/min", m.bpm)
        } else {
            format!("{src} · hört zu")
        };
        switch_row(ui, "Auf Musik reagieren", Some(&sub), &mut s.music);
        switch_row(ui, "Neigen lenkt mit", Some("Handy kippen: Teile fallen, Blick folgt"), &mut s.tilt_on);
        section(ui, "Pegelanzeige");
        eq_style_chips(ui, s);
        divider(ui);

        let kinds = s.kinds.iter().filter(|k| **k).count();
        let beat_fx: Vec<&str> = [
            (s.beat_rot, "Drehung"),
            (s.drop_on, "Drop"),
            (s.auto_mirror != AutoMirror::Off, "Spiegelwechsel"),
            (s.tempo_flight && s.tunnel, "Flug im Takt"),
        ]
        .into_iter()
        .filter_map(|(on, n)| on.then_some(n))
        .collect();
        let groups = s.eq_groups.iter().filter(|g| **g).count();
        let rows: Vec<(Page, Page, String)> = vec![
            (Page::Mirror, Page::Mirror, format!("{} · {}", s.mirror.label(), if s.chamber == Chamber::Oil { "in Öl" } else { "lose Teile" })),
            (Page::Motion, Page::Motion, if s.auto_rotate { format!("Automatisch · Tempo {}", num(s.speed, 2)) } else { "Von Hand".into() }),
            (Page::Picture, Page::Picture, format!("Größe {} · Spiegelgüte {} %", num(s.size, 2), num(s.reflectance * 100.0, 1))),
            (Page::Music, Page::Music, format!("Empfindlichkeit {}{}", num(s.music_sens, 1), if s.tunnel { format!(" · Tanzen {}", num(s.dance, 1)) } else { String::new() })),
            (
                Page::Equalizer,
                Page::Equalizer,
                if !s.tunnel {
                    "nur im Spiegeltunnel".into()
                } else if s.eq_on {
                    format!("{groups} von 5 Frequenzgruppen · {} Bänder", s.eq_bands)
                } else {
                    "Aus".into()
                },
            ),
            (Page::Beat, Page::Beat, if beat_fx.is_empty() { "Aus".into() } else { beat_fx.join(" · ") }),
            (Page::Light, Page::Light, format!("Helligkeit {} · Lichtkern {}", num(s.exposure, 1), num(s.hotspot, 1))),
            (
                Page::Screen,
                Page::Screen,
                format!(
                    "{} · Blitze {} %",
                    format!("OLED · Schwarz {}", num(s.oled_black, 1)),
                    num(s.flash_strength * 100.0, 0)
                ),
            ),
            (Page::Pieces, Page::Pieces, format!("Füllmenge {} · {kinds} von {} Sorten", num(s.fill, 2), Kind::ALL.len())),
            (
                Page::Tilt,
                Page::Tilt,
                format!(
                    "Neigen {} · Rucken {} · Party {}",
                    if s.tilt_on { "an" } else { "aus" },
                    if s.jolt_on { "an" } else { "aus" },
                    if s.party_on { format!("{} s", num(s.party_secs, 0)) } else { "aus".into() }
                ),
            ),
            (Page::Presets, Page::Presets, format!("4 eingebaute{}", if presets.is_empty() { String::new() } else { format!(" · {} eigene", presets.len()) })),
        ];
        for (icon, page, summary) in rows {
            if nav_row(ui, icon, page.title(), &summary).clicked() {
                self.page = page;
            }
        }
        divider(ui);
        if !self.confirm_reset {
            ui.add_space(8.0);
            if text_button(ui, "Auf Standard zurücksetzen") {
                self.confirm_reset = true;
            }
        } else {
            note(ui, "Alle Einstellungen auf Standard zurücksetzen? Die Ansicht bleibt.");
            match button_row(ui, &["Abbrechen", "Zurücksetzen"]) {
                Some(0) => self.confirm_reset = false,
                Some(1) => {
                    let (tunnel, dark) = (s.tunnel, s.tunnel_dark);
                    *s = Settings::default();
                    s.tunnel = tunnel;
                    s.tunnel_dark = dark;
                    self.confirm_reset = false;
                }
                _ => {}
            }
        }
        note(ui, &format!("Wischen auf dem Bild: drehen · {:.0} Bilder/s · Version {}", info.fps, crate::VERSION));
    }

    fn page_presets(&mut self, ui: &mut egui::Ui, s: &mut Settings, presets: &mut Vec<Preset>, a: &mut Actions) {
        let now = ui.input(|i| i.time);
        note(ui, "Antippen wendet die Voreinstellung an. Die Musikquelle bleibt.");
        section(ui, "Eingebaut");
        for p in builtin_presets() {
            let sub = preset_summary(&p.settings);
            if nav_row(ui, Page::Presets, &p.name, &sub).clicked() {
                apply_preset(s, &p.settings);
                self.applied = Some((p.name.clone(), now));
            }
        }
        section(ui, "Eigene");
        let mut remove = None;
        for (i, p) in presets.iter().enumerate() {
            let (clicked, delete) = preset_row(ui, &p.name, &preset_summary(&p.settings));
            if clicked {
                apply_preset(s, &p.settings);
                self.applied = Some((p.name.clone(), now));
            }
            if delete {
                remove = Some(i);
            }
        }
        if let Some(i) = remove {
            presets.remove(i);
            a.presets_changed = true;
        }
        if presets.is_empty() {
            note(ui, "Noch keine eigenen Voreinstellungen.");
        }
        ui.add_space(8.0);
        if filled_button(ui, "Aktuelle Einstellungen speichern") {
            let n = (1..).find(|n| !presets.iter().any(|p| p.name == format!("Eigene {n}"))).unwrap_or(1);
            presets.push(Preset { name: format!("Eigene {n}"), settings: s.clone() });
            a.presets_changed = true;
            self.applied = Some((format!("Gespeichert als „Eigene {n}“"), now));
        }
        if let Some((name, t)) = &self.applied {
            if now - t < 2.5 {
                let msg = if name.starts_with("Gespeichert") { name.clone() } else { format!("„{name}“ angewendet") };
                note(ui, &msg);
            }
        }
    }
}

fn preset_summary(p: &Settings) -> String {
    let mode = if !p.tunnel {
        "Klassisch"
    } else if p.tunnel_dark {
        "Tunnel, leuchtend"
    } else {
        "Tunnel, hell"
    };
    let rot = if !p.beat_rot {
        ""
    } else {
        match p.beat_rot_style {
            RotStyle::Musical => " · Drehung musikalisch",
            RotStyle::Smooth => " · Drehung gleitend",
            RotStyle::Ratchet => " · Drehung ruckweise",
            RotStyle::Swing => " · Drehung hin und her",
        }
    };
    format!("{mode}{rot}")
}

fn page_mirror(ui: &mut egui::Ui, s: &mut Settings) {
    section(ui, "Endloses Muster");
    for m in &Mirror::ALL[..4] {
        if radio_row(ui, m.label(), s.mirror == *m).clicked() {
            s.mirror = *m;
        }
    }
    section(ui, "Stern im Kreis");
    let tunnel = s.tunnel;
    ui.add_enabled_ui(!tunnel, |ui| {
        for m in &Mirror::ALL[4..] {
            if radio_row(ui, m.label(), s.mirror == *m).clicked() {
                s.mirror = *m;
            }
        }
    });
    if tunnel {
        note(ui, "Nur in der klassischen Ansicht. Im Tunnel gilt dafür: 3 Spiegel · 60°.");
    }
    section(ui, "Objektkammer");
    segmented(ui, &[("Lose Teile", Chamber::Dry), ("In Öl", Chamber::Oil)], &mut s.chamber);
    section(ui, "Ansicht");
    segmented(ui, &[("Ganzer Bildschirm", false), ("Guckloch", true)], &mut s.eyepiece);
}

fn page_motion(ui: &mut egui::Ui, s: &mut Settings) {
    switch_row(ui, "Automatisch drehen", None, &mut s.auto_rotate);
    if slider_row(ui, "Tempo und Richtung", &mut s.speed, -0.8..=0.8, |v| num(v, 2)).changed() {
        s.auto_rotate = true;
    }
    slider_row(ui, "Lebhaftigkeit", &mut s.liveliness, 0.4..=2.5, |v| num(v, 1));
    note(ui, "Wischen auf dem Bild dreht von Hand. Drehung im Takt der Musik: unter „Takt & Drop“.");
}

fn page_picture(ui: &mut egui::Ui, s: &mut Settings) {
    slider_row(ui, "Bildgröße", &mut s.size, 0.012..=1.2, |v| num(v, 2));
    slider_row(ui, "Spiegelgüte", &mut s.reflectance, 0.82..=1.0, |v| format!("{} %", num(v * 100.0, 1)));
    note(ui, if s.reflectance >= 0.92 { "Oberflächenspiegel" } else { "Glasspiegel, hinten belegt" });
    section(ui, "Raum (3D)");
    switch_row(ui, "Blick schwebt", Some("Die Ansicht bewegt sich leicht von selbst"), &mut s.eye_drift);
    let tunnel = s.tunnel;
    ui.add_enabled_ui(!tunnel, |ui| {
        slider_row(ui, "Raumtiefe", &mut s.depth, 0.0..=3.0, |v| num(v, 2));
    });
    if tunnel {
        note(ui, "Raumtiefe nur in der klassischen Ansicht");
    }
    ui.add_enabled_ui(tunnel, |ui| {
        slider_row(ui, "Fluggeschwindigkeit", &mut s.fly_speed, 0.0..=3.0, |v| num(v, 2));
        slider_row(ui, "Schärfentiefe", &mut s.dof, 0.0..=2.5, |v| num(v, 2));
    });
    if !tunnel {
        note(ui, "Flug und Schärfentiefe nur im Spiegeltunnel");
    }
    section(ui, "Qualität");
    ui.add_enabled_ui(!tunnel, |ui| {
        switch_row(ui, "Kantenglättung", Some("4-fach"), &mut s.antialias);
        switch_row(ui, "Bewegungsunschärfe", None, &mut s.motion_blur);
    });
    if tunnel {
        note(ui, "nur in der klassischen Ansicht");
    }
}

fn page_music(ui: &mut egui::Ui, s: &mut Settings, info: &MenuInfo) {
    let m = info.music;
    switch_row(ui, "Auf Musik reagieren", None, &mut s.music);
    if cfg!(target_os = "android") {
        s.music_source = Source::Microphone;
        note(ui, "Quelle: Mikrofon. Android lässt Apps die Wiedergabe anderer Apps nicht mithören.");
    } else {
        segmented(ui, &[("Wiedergabe", Source::Playback), ("Mikrofon", Source::Microphone)], &mut s.music_source);
        ui.add_space(4.0);
    }
    ui.add_enabled_ui(s.music, |ui| {
        slider_row(ui, "Empfindlichkeit", &mut s.music_sens, 0.3..=2.5, |v| num(v, 2));
        section(ui, "Pegelanzeige");
        note(ui, "Am unteren Rand, solange Musik läuft");
        eq_style_chips(ui, s);
        ui.add_enabled_ui(s.eq_bars, |ui| {
            slider_row(ui, "Höhe", &mut s.eq_height, 0.1..=0.5, |v| format!("{} %", (v * 100.0).round()));
        });
        meter(ui, "Bässe", m.bass);
        meter(ui, "Mitten", m.mid);
        meter(ui, "Höhen", m.high);
        if s.music && !m.active {
            note(ui, "Gerade kommt kein Ton an");
        } else if m.bpm > 0.0 {
            note(ui, &format!("Takt: {:.0} Schläge/min", m.bpm));
        }
        let tunnel = s.tunnel;
        flash_controls(ui, s);
        section(ui, "Steine tanzen");
        ui.add_enabled_ui(tunnel, |ui| {
            slider_row(ui, "Stärke", &mut s.dance, 0.0..=2.0, |v| num(v, 2));
        });
        if !tunnel {
            note(ui, "nur im Spiegeltunnel · klassisch gibt jeder Bass-Schlag der Kammer einen Dreh");
        }
        section(ui, "Lichtspuren");
        let dark = tunnel && s.tunnel_dark;
        ui.add_enabled_ui(dark, |ui| {
            slider_row(ui, "Stärke", &mut s.trails, 0.0..=2.5, |v| num(v, 2));
            slider_row(ui, "Länge", &mut s.trail_len, 0.2..=3.0, |v| num(v, 2));
            slider_row(ui, "Grundspur", &mut s.trail_base, 0.0..=1.0, |v| num(v, 2));
        });
        note(ui, if dark { "Grundspur: Streifen auch ohne Musik" } else { "nur im dunklen Spiegeltunnel" });
        section(ui, "Farbthema nach Lautstärke");
        ui.add_enabled_ui(tunnel, |ui| {
            slider_row(ui, "Stärke", &mut s.theme, 0.0..=1.0, |v| num(v, 2));
            theme_chips(ui, s);
            meter(ui, "Lautheit", m.loud);
        });
    });
}

fn page_equalizer(ui: &mut egui::Ui, s: &mut Settings, info: &MenuInfo) {
    let m = info.music;
    let ok = s.tunnel && s.music;
    if !s.tunnel {
        note(ui, "Die Equalizer-Steine gibt es nur im Spiegeltunnel.");
    } else if !s.music {
        note(ui, "Erst „Auf Musik reagieren“ einschalten.");
    }
    ui.add_enabled_ui(ok, |ui| {
        switch_row(ui, "Equalizer-Steine", Some("Jeder Stein hört auf sein eigenes Frequenzband"), &mut s.eq_on);
        ui.add_enabled_ui(s.eq_on, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                let w = ui.available_width() - PAD;
                crate::ui::spectrum(ui, s, &m, w, 56.0);
            });
            section(ui, "Frequenzgruppen");
            for g in 0..EQ_GROUP_INFO.len() {
                let (name, range, a, b) = EQ_GROUP_INFO[g];
                let level = m.spectrum[a..b].iter().cloned().fold(0.0f32, f32::max);
                switch_row_meter(ui, name, range, &mut s.eq_groups[g], level);
                if s.eq_groups[g] {
                    slider_row(ui, "Anteil", &mut s.eq_group_gain[g], 0.0..=2.5, |v| format!("{} %", num(v * 100.0, 0)));
                }
            }
            divider(ui);
            switch_row(
                ui,
                "Auf alle Steine verteilen",
                Some(if s.eq_spread {
                    "Alle Steine tanzen zu den gewählten Gruppen"
                } else {
                    "Steine ausgeschalteter Gruppen bleiben ruhig"
                }),
                &mut s.eq_spread,
            );
            section(ui, "Feinheiten");
            slider_row(ui, "Stärke", &mut s.eq_strength, 0.0..=2.5, |v| num(v, 2));
            let mut bands = s.eq_bands as f32;
            if slider_row(ui, "Bänder", &mut bands, 8.0..=32.0, |v| format!("{}", v.round() as u32)).changed() {
                s.eq_bands = bands.round() as u32;
            }
            slider_row(ui, "Schärfe", &mut s.eq_curve, 0.5..=3.0, |v| num(v, 2));
            section(ui, "Steine verteilt nach");
            segmented(ui, &[("Größe", false), ("Farbe", true)], &mut s.eq_by_color);
            note(ui, if s.eq_by_color { "Rot = Bass … Violett = Höhen" } else { "Große Steine = Bass, kleine = Höhen" });
        });
    });
}

fn page_beat(ui: &mut egui::Ui, s: &mut Settings, info: &MenuInfo) {
    if !s.music {
        note(ui, "Erst „Auf Musik reagieren“ einschalten.");
    }
    let tunnel = s.tunnel;
    ui.add_enabled_ui(s.music, |ui| {
        section(ui, "Drehung im Takt");
        switch_row(ui, "Drehung folgt der Musik", None, &mut s.beat_rot);
        ui.add_enabled_ui(s.beat_rot, |ui| {
            chips(
                ui,
                &[("Musikalisch", RotStyle::Musical), ("Gleitend", RotStyle::Smooth), ("Ruckweise", RotStyle::Ratchet), ("Hin und her", RotStyle::Swing)],
                &mut s.beat_rot_style,
            );
            slider_row(ui, "Grad je Schlag", &mut s.beat_rot_deg, 2.0..=60.0, |v| format!("{}°", v.round()));
            section_small(ui, "Auf jeden");
            segmented(ui, &[("Schlag", 1u32), ("2. Schlag", 2), ("4. Schlag", 4)], &mut s.beat_rot_div);
            ui.add_space(4.0);
            if s.beat_rot_style == RotStyle::Musical {
                slider_row(ui, "Akzente", &mut s.rot_accent, 0.0..=1.0, |v| num(v, 2));
                note(ui, "Kräftige Schläge drehen weiter, Hi-Hats zucken zurück");
                slider_row(ui, "Federung", &mut s.rot_spring, 0.0..=1.0, |v| num(v, 2));
                note(ui, "0 = setzt weich auf, 1 = schwingt deutlich nach");
                section_small(ui, "Richtung wechseln");
                chips(ui, &[("Nie", RotFlip::Never), ("Alle 8 Schläge", RotFlip::Every8), ("Alle 16", RotFlip::Every16), ("Beim Drop", RotFlip::OnDrop)], &mut s.rot_flip);
            }
            if matches!(s.beat_rot_style, RotStyle::Musical | RotStyle::Smooth) {
                slider_row(ui, "Atmen mit der Lautstärke", &mut s.rot_breath, 0.0..=1.0, |v| num(v, 2));
            }
        });

        section(ui, "Drop");
        switch_row(ui, "Auf Drops reagieren", Some("Nach einer leisen Passage wird es plötzlich laut"), &mut s.drop_on);
        ui.add_enabled_ui(s.drop_on, |ui| {
            ui.add_enabled_ui(tunnel, |ui| {
                slider_row(ui, "Lichtblitz", &mut s.drop_flash, 0.0..=2.5, |v| num(v, 2));
            });
            switch_row(ui, "Teile auseinanderwirbeln", None, &mut s.drop_scatter);
            switch_row(ui, "Neu befüllen", None, &mut s.drop_refill);
        });
        if info.music.drop {
            note(ui, "DROP!");
        }

        section(ui, "Spiegel wechseln");
        chips(ui, &[("Nie", AutoMirror::Off), ("Beim Drop", AutoMirror::OnDrop), ("Alle 16 Schläge", AutoMirror::Every16), ("Alle 32", AutoMirror::Every32)], &mut s.auto_mirror);

        if !cfg!(target_os = "android") {
            section(ui, "Stereo");
            ui.add_enabled_ui(tunnel && s.music_source == Source::Playback, |ui| {
                switch_row(ui, "Links/rechts getrennt leuchten", None, &mut s.stereo_on);
                slider_row(ui, "Stärke", &mut s.stereo_strength, 0.0..=1.0, |v| num(v, 2));
            });
        }

        section(ui, "Flug im Takt");
        ui.add_enabled_ui(tunnel, |ui| {
            switch_row(ui, "Fluggeschwindigkeit nach Tempo", None, &mut s.tempo_flight);
            ui.add_enabled_ui(s.tempo_flight, |ui| {
                section_small(ui, "Ein Spiegelabschnitt je");
                segmented(ui, &[("16 Schläge", 16u32), ("32", 32), ("64", 64)], &mut s.tempo_beats);
            });
        });
        if !tunnel {
            note(ui, "nur im Spiegeltunnel");
        }
    });
}

fn page_light(ui: &mut egui::Ui, s: &mut Settings) {
    slider_row(ui, "Helligkeit", &mut s.exposure, -2.0..=2.0, |v| num(v, 1));
    slider_row(ui, "Lichtkern", &mut s.hotspot, 0.0..=4.0, |v| num(v, 1));
    slider_row(ui, "Lichtfarbe", &mut s.warmth, 0.0..=1.0, |v| num(v, 2));
    note(ui, "0 = Tageslicht, 1 = Glühlampe");
    slider_row(ui, "Leuchten", &mut s.glow, 0.0..=0.3, |v| num(v, 2));
}

fn page_screen(ui: &mut egui::Ui, s: &mut Settings) {
    note(ui, "Immer OLED: schwarzer Hintergrund – die Pixel sind wirklich aus –, nur die Gläser leuchten, in voller Farbkraft.");
    slider_row(ui, "Schwarz", &mut s.oled_black, 0.0..=1.0, |v| num(v, 2));
    note(ui, "Wie stark dunkle Schleier und schwaches Glimmen zu Schwarz werden");
    flash_controls(ui, s);
}

/// Lichtblitze auf Schläge und Drops
fn flash_controls(ui: &mut egui::Ui, s: &mut Settings) {
    section(ui, "Lichtblitze");
    slider_row(ui, "Stärke", &mut s.flash_strength, 0.0..=1.5, |v| format!("{} %", num(v * 100.0, 0)));
    slider_row(ui, "Weichheit", &mut s.flash_soft, 0.0..=1.0, |v| num(v, 2));
    note(ui, "Wie hell Schläge und Drops aufblitzen und wie sanft sie einsetzen. 0 % = keine Blitze. Nur im Spiegeltunnel.");
}

fn page_pieces(ui: &mut egui::Ui, s: &mut Settings) {
    slider_row(ui, "Füllmenge", &mut s.fill, 0.3..=1.2, |v| num(v, 2));
    section(ui, "Sorten");
    for k in Kind::ALL {
        switch_row(ui, k.label(), None, &mut s.kinds[k.index()]);
    }
    note(ui, "Änderungen wirken sofort · „Neu befüllen“ mischt alles neu");
}

fn page_tilt(ui: &mut egui::Ui, s: &mut Settings, a: &mut Actions) {
    if !cfg!(target_os = "android") {
        note(ui, "Neigen und Schütteln nur auf dem Handy oder Tablet; die Party startet hier mit P.");
    }
    section(ui, "Neigen");
    switch_row(ui, "Gerät neigen lenkt mit", Some("Klassisch: die Teile fallen zur unteren Kante · Tunnel: der Blick folgt"), &mut s.tilt_on);
    ui.add_enabled_ui(s.tilt_on, |ui| {
        slider_row(ui, "Stärke", &mut s.tilt_strength, 0.0..=1.0, |v| num(v, 2));
    });
    note(ui, "Solange das Menü offen ist, bleibt das Bild stehen.");
    section(ui, "Rucken");
    switch_row(ui, "Rucken bewegt die Steine", Some("Ein Ruck am Handy schubst die Steine – sie bleiben träge zurück wie in einem echten Kaleidoskop"), &mut s.jolt_on);
    ui.add_enabled_ui(s.jolt_on, |ui| {
        slider_row(ui, "Stärke", &mut s.jolt_strength, 0.0..=1.0, |v| num(v, 2));
    });
    section(ui, "Schütteln = Party");
    switch_row(ui, "Schütteln startet eine Party", Some("Schwung, Regenbogenfarben, Lichtspuren und eigener Takt – auch ohne Musik"), &mut s.party_on);
    ui.add_enabled_ui(s.party_on, |ui| {
        slider_row(ui, "Dauer", &mut s.party_secs, 3.0..=20.0, |v| format!("{} s", v.round()));
        slider_row(ui, "Empfindlichkeit", &mut s.shake_sens, 0.0..=1.0, |v| num(v, 2));
        note(ui, "Höher = schon leichtes Schütteln reicht");
    });
    if filled_button(ui, "Party jetzt!") {
        a.party = true;
    }
    note(ui, "Die Lichtblitze der Party richten sich nach „Bildschirm · Lichtblitze“.");
}

// ---------- Bausteine ----------

/// Zahl mit Dezimalkomma
fn num(v: f32, dec: usize) -> String {
    format!("{v:.dec$}").replace('.', ",").replace("-0,00", "0,00")
}

/// Farbe für ausgegraute Bereiche abschwächen (Material: 38 %)
fn fade(ui: &egui::Ui, c: Color32) -> Color32 {
    if ui.is_enabled() { c } else { c.gamma_multiply(0.38) }
}

fn galley(ui: &egui::Ui, text: &str, size: f32, color: Color32, wrap: f32) -> Arc<Galley> {
    ui.painter().layout(text.to_owned(), FontId::proportional(size), color, wrap)
}

/// Gedrückt-Zustand: leichte Aufhellung
fn pressed(ui: &egui::Ui, rect: Rect, resp: &egui::Response, radius: impl Into<CornerRadius>) {
    if resp.is_pointer_button_down_on() && ui.is_enabled() {
        ui.painter().rect_filled(rect, radius, ON_SURFACE.gamma_multiply(0.10));
    }
}

fn section(ui: &mut egui::Ui, title: &str) {
    let w = ui.available_width();
    let g = galley(ui, title, 14.0, fade(ui, PRIMARY), w - 2.0 * PAD);
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y + 28.0), Sense::hover());
    ui.painter().galley(pos2(r.left() + PAD, r.bottom() - g.size().y - 8.0), g, PRIMARY);
}

fn section_small(ui: &mut egui::Ui, title: &str) {
    let w = ui.available_width();
    let g = galley(ui, title, 13.0, fade(ui, ON_SURFACE_VAR), w - 2.0 * PAD);
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y + 14.0), Sense::hover());
    ui.painter().galley(pos2(r.left() + PAD, r.bottom() - g.size().y - 6.0), g, ON_SURFACE_VAR);
}

fn note(ui: &mut egui::Ui, text: &str) {
    let w = ui.available_width();
    let g = galley(ui, text, 13.5, fade(ui, ON_SURFACE_VAR), w - 2.0 * PAD);
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y + 16.0), Sense::hover());
    ui.painter().galley(pos2(r.left() + PAD, r.top() + 8.0), g, ON_SURFACE_VAR);
}

fn divider(ui: &mut egui::Ui) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 17.0), Sense::hover());
    ui.painter().line_segment([pos2(r.left() + PAD, r.center().y), pos2(r.right() - PAD, r.center().y)], Stroke::new(1.0, SURFACE_HIGHEST));
}

/// Zeile mit Titel, Untertitel und Schalter rechts; die ganze Zeile ist antippbar
fn switch_row(ui: &mut egui::Ui, title: &str, sub: Option<&str>, value: &mut bool) -> egui::Response {
    switch_row_impl(ui, title, sub, value, None)
}

/// Wie `switch_row`, mit kleinem Pegelbalken unter dem Untertitel
fn switch_row_meter(ui: &mut egui::Ui, title: &str, sub: &str, value: &mut bool, level: f32) -> egui::Response {
    switch_row_impl(ui, title, Some(sub), value, Some(level))
}

fn switch_row_impl(ui: &mut egui::Ui, title: &str, sub: Option<&str>, value: &mut bool, level: Option<f32>) -> egui::Response {
    let w = ui.available_width();
    let text_w = w - 2.0 * PAD - 52.0 - 16.0;
    let tg = galley(ui, title, 16.0, fade(ui, ON_SURFACE), text_w);
    let sg = sub.map(|t| galley(ui, t, 13.5, fade(ui, ON_SURFACE_VAR), text_w));
    let th = tg.size().y + sg.as_ref().map_or(0.0, |g| g.size().y + 2.0) + if level.is_some() { 10.0 } else { 0.0 };
    let h = (th + 24.0).max(56.0);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    pressed(ui, rect, &resp, 0.0);
    let p = ui.painter();
    let mut y = rect.center().y - th / 2.0;
    let tgh = tg.size().y;
    p.galley(pos2(rect.left() + PAD, y), tg, ON_SURFACE);
    y += tgh + 2.0;
    if let Some(g) = sg {
        let gh = g.size().y;
        p.galley(pos2(rect.left() + PAD, y), g, ON_SURFACE_VAR);
        y += gh;
    }
    if let Some(l) = level {
        let bar = Rect::from_min_size(pos2(rect.left() + PAD, y + 5.0), vec2(text_w.min(180.0), 4.0));
        p.rect_filled(bar, 2.0, fade(ui, SURFACE_HIGHEST));
        let on = if *value { PRIMARY } else { OUTLINE };
        p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * l.clamp(0.0, 1.0), 4.0)), 2.0, fade(ui, on));
    }
    // Schalter nach Material 3
    let t = ui.ctx().animate_bool_with_time(resp.id, *value, 0.15);
    let track = Rect::from_center_size(pos2(rect.right() - PAD - 26.0, rect.center().y), vec2(52.0, 32.0));
    if *value {
        p.rect_filled(track, 16.0, fade(ui, PRIMARY));
    } else {
        p.rect_filled(track, 16.0, fade(ui, SURFACE_HIGHEST));
        p.rect_stroke(track, 16.0, Stroke::new(2.0, fade(ui, OUTLINE)), egui::StrokeKind::Inside);
    }
    let r = egui::lerp(8.0..=12.0, t) + if resp.is_pointer_button_down_on() { 2.0 } else { 0.0 };
    let x = egui::lerp((track.left() + 16.0)..=(track.right() - 16.0), t);
    let thumb = if *value { ON_PRIMARY } else { OUTLINE };
    p.circle_filled(pos2(x, track.center().y), r, fade(ui, thumb));
    resp
}

/// Schieberegler nach Material 3 über die volle Breite, mit Titel und Wert darüber.
/// Waagrecht ziehen stellt ein, senkrecht ziehen blättert die Seite weiter, Antippen springt hin.
fn slider_row(ui: &mut egui::Ui, title: &str, value: &mut f32, range: RangeInclusive<f32>, fmt: impl Fn(f32) -> String) -> egui::Response {
    let w = ui.available_width();
    let (trow, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
    let p = ui.painter();
    p.text(pos2(trow.left() + PAD, trow.bottom() - 4.0), egui::Align2::LEFT_BOTTOM, title, FontId::proportional(16.0), fade(ui, ON_SURFACE));
    p.text(pos2(trow.right() - PAD, trow.bottom() - 4.0), egui::Align2::RIGHT_BOTTOM, fmt(*value), FontId::proportional(14.0), fade(ui, ON_SURFACE_VAR));
    let (rect, mut resp) = ui.allocate_exact_size(vec2(w, 48.0), Sense::click_and_drag());
    let track = Rect::from_min_max(pos2(rect.left() + PAD + 2.0, rect.center().y - 8.0), pos2(rect.right() - PAD - 2.0, rect.center().y + 8.0));
    let (lo, hi) = (*range.start(), *range.end());
    let to_val = |x: f32| lo + ((x - track.left()) / track.width()).clamp(0.0, 1.0) * (hi - lo);
    let id = resp.id;
    let before = *value;
    if resp.drag_started() {
        ui.data_mut(|d| d.insert_temp(id, (Vec2::ZERO, 0u8)));
    }
    if resp.dragged() {
        let (mut acc, mut mode): (Vec2, u8) = ui.data(|d| d.get_temp(id)).unwrap_or((Vec2::ZERO, 0));
        let d = resp.drag_delta();
        acc += d;
        if mode == 0 && acc.length() > 6.0 {
            mode = if acc.x.abs() >= acc.y.abs() { 1 } else { 2 };
            if mode == 2 {
                ui.scroll_with_delta(vec2(0.0, acc.y));
            }
        } else if mode == 2 {
            ui.scroll_with_delta(vec2(0.0, d.y));
        }
        if mode == 1 {
            if let Some(pos) = resp.interact_pointer_pos() {
                *value = to_val(pos.x);
            }
        }
        ui.data_mut(|dd| dd.insert_temp(id, (acc, mode)));
    } else if resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            *value = to_val(pos.x);
        }
    }
    if *value != before {
        resp.mark_changed();
    }
    let t = ((*value - lo) / (hi - lo)).clamp(0.0, 1.0);
    let hx = track.left() + t * track.width();
    let p = ui.painter();
    let gap = 6.0;
    if hx - gap > track.left() + 1.0 {
        p.rect_filled(Rect::from_min_max(track.min, pos2(hx - gap, track.bottom())), CornerRadius { nw: 8, sw: 8, ne: 2, se: 2 }, fade(ui, PRIMARY));
    }
    if hx + gap < track.right() - 1.0 {
        p.rect_filled(Rect::from_min_max(pos2(hx + gap, track.top()), track.max), CornerRadius { nw: 2, sw: 2, ne: 8, se: 8 }, fade(ui, SECONDARY_CONTAINER));
        p.circle_filled(pos2(track.right() - 8.0, track.center().y), 2.0, fade(ui, PRIMARY));
    }
    let hw = if resp.is_pointer_button_down_on() { 2.0 } else { 4.0 };
    p.rect_filled(Rect::from_center_size(pos2(hx, track.center().y), vec2(hw, 44.0)), 2.0, fade(ui, PRIMARY));
    resp
}

/// Segmentierte Schaltfläche (eine Auswahl aus wenigen)
fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, items: &[(&str, T)], value: &mut T) -> bool {
    let w = ui.available_width();
    let base = ui.next_auto_id();
    let (row, _) = ui.allocate_exact_size(vec2(w, 48.0), Sense::hover());
    let r = Rect::from_min_max(pos2(row.left() + PAD, row.top() + 4.0), pos2(row.right() - PAD, row.bottom() - 4.0));
    let n = items.len();
    let sw = r.width() / n as f32;
    let mut changed = false;
    for (i, (label, v)) in items.iter().enumerate() {
        let seg = Rect::from_min_size(pos2(r.left() + i as f32 * sw, r.top()), vec2(sw, r.height()));
        let resp = ui.interact(seg, base.with(i), Sense::click());
        let rad = CornerRadius {
            nw: if i == 0 { 20 } else { 0 },
            sw: if i == 0 { 20 } else { 0 },
            ne: if i == n - 1 { 20 } else { 0 },
            se: if i == n - 1 { 20 } else { 0 },
        };
        let sel = *value == *v;
        if sel {
            ui.painter().rect_filled(seg, rad, fade(ui, SECONDARY_CONTAINER));
        }
        pressed(ui, seg, &resp, rad);
        if resp.clicked() && !sel {
            *value = *v;
            changed = true;
        }
        let color = fade(ui, if sel { ON_SECONDARY_CONTAINER } else { ON_SURFACE });
        let mut size = 14.0;
        let mut g = galley(ui, label, size, color, f32::INFINITY);
        let check = if sel { 18.0 } else { 0.0 };
        while g.size().x + check > sw - 12.0 && size > 11.0 {
            size -= 0.5;
            g = galley(ui, label, size, color, f32::INFINITY);
        }
        let x0 = seg.center().x - (g.size().x + check) / 2.0;
        if sel {
            check_mark(ui.painter(), pos2(x0 + 6.0, seg.center().y), color);
        }
        let gy = seg.center().y - g.size().y / 2.0;
        ui.painter().galley(pos2(x0 + check, gy), g, color);
        if i > 0 {
            ui.painter().line_segment([pos2(seg.left(), seg.top()), pos2(seg.left(), seg.bottom())], Stroke::new(1.0, fade(ui, OUTLINE)));
        }
    }
    ui.painter().rect_stroke(r, 20.0, Stroke::new(1.0, fade(ui, OUTLINE)), egui::StrokeKind::Inside);
    changed
}

/// Auswahl-Chips, umbrechend
fn chips<T: PartialEq + Copy>(ui: &mut egui::Ui, items: &[(&str, T)], value: &mut T) -> bool {
    let w = ui.available_width();
    let maxw = w - 2.0 * PAD;
    let gap = 8.0;
    // erst messen, dann Platz belegen
    let sizes: Vec<f32> = items
        .iter()
        .map(|(l, v)| galley(ui, l, 14.0, ON_SURFACE, f32::INFINITY).size().x + 32.0 + if *value == *v { 18.0 } else { 0.0 })
        .collect();
    let mut pos = Vec::new();
    let (mut x, mut y) = (0.0f32, 0.0f32);
    for sw in &sizes {
        if x > 0.0 && x + sw > maxw {
            x = 0.0;
            y += 32.0 + gap;
        }
        pos.push((x, y));
        x += sw + gap;
    }
    let base = ui.next_auto_id();
    let (area, _) = ui.allocate_exact_size(vec2(w, y + 32.0 + 16.0), Sense::hover());
    let mut changed = false;
    for (i, ((label, v), (cx, cy))) in items.iter().zip(&pos).enumerate() {
        let r = Rect::from_min_size(pos2(area.left() + PAD + cx, area.top() + 8.0 + cy), vec2(sizes[i], 32.0));
        let resp = ui.interact(r, base.with(i), Sense::click());
        let sel = *value == *v;
        if sel {
            ui.painter().rect_filled(r, 8.0, fade(ui, SECONDARY_CONTAINER));
        } else {
            ui.painter().rect_stroke(r, 8.0, Stroke::new(1.0, fade(ui, OUTLINE)), egui::StrokeKind::Inside);
        }
        pressed(ui, r, &resp, 8.0);
        let color = fade(ui, if sel { ON_SECONDARY_CONTAINER } else { ON_SURFACE_VAR });
        let mut tx = r.left() + 16.0;
        if sel {
            check_mark(ui.painter(), pos2(r.left() + 14.0, r.center().y), color);
            tx += 18.0;
        }
        ui.painter().text(pos2(tx, r.center().y), egui::Align2::LEFT_CENTER, *label, FontId::proportional(14.0), color);
        if resp.clicked() && !sel {
            *value = *v;
            changed = true;
        }
    }
    changed
}

/// Farbthemen als Chips mit zwei Farbpunkten
/// Pegelanzeige wählen: aus oder einer der Stile
fn eq_style_chips(ui: &mut egui::Ui, s: &mut Settings) {
    let mut items: Vec<(&str, Option<EqStyle>)> = vec![("Aus", None)];
    items.extend(EqStyle::ALL.iter().map(|st| (st.label(), Some(*st))));
    let mut v = s.eq_bars.then_some(s.eq_style);
    if chips(ui, &items, &mut v) {
        s.eq_bars = v.is_some();
        if let Some(st) = v {
            s.eq_style = st;
        }
    }
}

fn theme_chips(ui: &mut egui::Ui, s: &mut Settings) {
    let w = ui.available_width();
    let maxw = w - 2.0 * PAD;
    let cw = ((maxw - 8.0) / 2.0).floor();
    let rows = THEMES.len().div_ceil(2);
    let base = ui.next_auto_id();
    let (area, _) = ui.allocate_exact_size(vec2(w, rows as f32 * 48.0 + 8.0), Sense::hover());
    let to_c = |c: [f32; 3]| Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8);
    for (i, (name, cool, hot)) in THEMES.iter().enumerate() {
        let r = Rect::from_min_size(pos2(area.left() + PAD + (i % 2) as f32 * (cw + 8.0), area.top() + 8.0 + (i / 2) as f32 * 48.0), vec2(cw, 40.0));
        let resp = ui.interact(r, base.with(i), Sense::click());
        let sel = s.theme_cool == *cool && s.theme_hot == *hot;
        if sel {
            ui.painter().rect_filled(r, 8.0, fade(ui, SECONDARY_CONTAINER));
        } else {
            ui.painter().rect_stroke(r, 8.0, Stroke::new(1.0, fade(ui, OUTLINE)), egui::StrokeKind::Inside);
        }
        pressed(ui, r, &resp, 8.0);
        ui.painter().circle_filled(pos2(r.left() + 18.0, r.center().y), 7.0, fade(ui, to_c(*cool)));
        ui.painter().circle_filled(pos2(r.left() + 32.0, r.center().y), 7.0, fade(ui, to_c(*hot)));
        let color = fade(ui, if sel { ON_SECONDARY_CONTAINER } else { ON_SURFACE_VAR });
        ui.painter().text(pos2(r.left() + 46.0, r.center().y), egui::Align2::LEFT_CENTER, *name, FontId::proportional(14.0), color);
        if resp.clicked() {
            s.theme_cool = *cool;
            s.theme_hot = *hot;
        }
    }
}

/// Zeile mit Auswahlpunkt links
fn radio_row(ui: &mut egui::Ui, title: &str, selected: bool) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 52.0), Sense::click());
    pressed(ui, rect, &resp, 0.0);
    let p = ui.painter();
    let c = pos2(rect.left() + PAD + 10.0, rect.center().y);
    p.circle_stroke(c, 9.0, Stroke::new(2.0, fade(ui, if selected { PRIMARY } else { ON_SURFACE_VAR })));
    if selected {
        p.circle_filled(c, 5.0, fade(ui, PRIMARY));
    }
    p.text(pos2(c.x + 26.0, c.y), egui::Align2::LEFT_CENTER, title, FontId::proportional(16.0), fade(ui, ON_SURFACE));
    resp
}

/// Listeneintrag mit Symbol, Titel, Zusammenfassung und Pfeil
fn nav_row(ui: &mut egui::Ui, icon: Page, title: &str, summary: &str) -> egui::Response {
    let w = ui.available_width();
    let text_w = w - 2.0 * PAD - 56.0 - 24.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 68.0), Sense::click());
    pressed(ui, rect, &resp, 0.0);
    let p = ui.painter();
    let ic = pos2(rect.left() + PAD + 20.0, rect.center().y);
    p.circle_filled(ic, 20.0, fade(ui, SECONDARY_CONTAINER));
    page_icon(p, icon, ic, fade(ui, ON_SECONDARY_CONTAINER));
    let x = rect.left() + PAD + 56.0;
    p.text(pos2(x, rect.center().y - 2.0), egui::Align2::LEFT_BOTTOM, title, FontId::proportional(16.0), fade(ui, ON_SURFACE));
    // Zusammenfassung einzeilig, notfalls gekürzt
    let mut text = summary.to_string();
    let mut g = galley(ui, &text, 13.5, fade(ui, ON_SURFACE_VAR), f32::INFINITY);
    while g.size().x > text_w && text.chars().count() > 4 {
        let n = text.chars().count();
        text = text.chars().take(n - 2).collect::<String>().trim_end().to_string() + "…";
        text = text.replace("……", "…");
        g = galley(ui, &text, 13.5, fade(ui, ON_SURFACE_VAR), f32::INFINITY);
    }
    p.galley(pos2(x, rect.center().y + 2.0), g, ON_SURFACE_VAR);
    chevron(p, pos2(rect.right() - PAD - 6.0, rect.center().y), fade(ui, ON_SURFACE_VAR));
    resp
}

/// Eigene Voreinstellung: antippen wendet an, Kreuz rechts löscht
fn preset_row(ui: &mut egui::Ui, title: &str, summary: &str) -> (bool, bool) {
    let w = ui.available_width();
    let base = ui.next_auto_id();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 64.0), Sense::click());
    let del = Rect::from_center_size(pos2(rect.right() - PAD - 12.0, rect.center().y), vec2(48.0, 48.0));
    let dresp = ui.interact(del, base.with("del"), Sense::click());
    if !dresp.is_pointer_button_down_on() {
        pressed(ui, rect, &resp, 0.0);
    } else {
        ui.painter().circle_filled(del.center(), 22.0, ON_SURFACE.gamma_multiply(0.12));
    }
    let p = ui.painter();
    p.text(pos2(rect.left() + PAD, rect.center().y - 2.0), egui::Align2::LEFT_BOTTOM, title, FontId::proportional(16.0), ON_SURFACE);
    p.text(pos2(rect.left() + PAD, rect.center().y + 2.0), egui::Align2::LEFT_TOP, summary, FontId::proportional(13.5), ON_SURFACE_VAR);
    cross(p, del.center(), 6.0, ON_SURFACE_VAR);
    (resp.clicked() && !dresp.clicked(), dresp.clicked())
}

/// Pegelanzeige mit Beschriftung
fn meter(ui: &mut egui::Ui, label: &str, v: f32) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
    let p = ui.painter();
    p.text(pos2(r.left() + PAD, r.center().y), egui::Align2::LEFT_CENTER, label, FontId::proportional(13.5), fade(ui, ON_SURFACE_VAR));
    let bar = Rect::from_min_max(pos2(r.left() + PAD + 80.0, r.center().y - 3.0), pos2(r.right() - PAD, r.center().y + 3.0));
    p.rect_filled(bar, 3.0, fade(ui, SURFACE_HIGHEST));
    p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * v.clamp(0.0, 1.0), bar.height())), 3.0, fade(ui, PRIMARY));
}

/// Gleich breite Knöpfe nebeneinander; der letzte ist hervorgehoben, wenn es mehrere sind
fn button_row(ui: &mut egui::Ui, labels: &[&str]) -> Option<usize> {
    let w = ui.available_width();
    let base = ui.next_auto_id();
    let (row, _) = ui.allocate_exact_size(vec2(w, 56.0), Sense::hover());
    let n = labels.len() as f32;
    let bw = (row.width() - 2.0 * PAD - 8.0 * (n - 1.0)) / n;
    let mut hit = None;
    for (i, l) in labels.iter().enumerate() {
        let r = Rect::from_min_size(pos2(row.left() + PAD + i as f32 * (bw + 8.0), row.top() + 8.0), vec2(bw, 40.0));
        let resp = ui.interact(r, base.with(i), Sense::click());
        ui.painter().rect_filled(r, 20.0, fade(ui, SECONDARY_CONTAINER));
        pressed(ui, r, &resp, 20.0);
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, *l, FontId::proportional(14.5), fade(ui, ON_SECONDARY_CONTAINER));
        if resp.clicked() {
            hit = Some(i);
        }
    }
    hit
}

fn filled_button(ui: &mut egui::Ui, label: &str) -> bool {
    let w = ui.available_width();
    let base = ui.next_auto_id();
    let (row, _) = ui.allocate_exact_size(vec2(w, 56.0), Sense::hover());
    let r = Rect::from_min_max(pos2(row.left() + PAD, row.top() + 8.0), pos2(row.right() - PAD, row.bottom() - 8.0));
    let resp = ui.interact(r, base.with(1), Sense::click());
    ui.painter().rect_filled(r, 20.0, fade(ui, PRIMARY));
    if resp.is_pointer_button_down_on() {
        ui.painter().rect_filled(r, 20.0, ON_PRIMARY.gamma_multiply(0.12));
    }
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, label, FontId::proportional(14.5), fade(ui, ON_PRIMARY));
    resp.clicked()
}

fn text_button(ui: &mut egui::Ui, label: &str) -> bool {
    let w = ui.available_width();
    let base = ui.next_auto_id();
    let (row, _) = ui.allocate_exact_size(vec2(w, 48.0), Sense::hover());
    let g = galley(ui, label, 14.5, PRIMARY, f32::INFINITY);
    let r = Rect::from_min_size(pos2(row.left() + PAD - 12.0, row.top() + 4.0), vec2(g.size().x + 24.0, 40.0));
    let resp = ui.interact(r, base.with(1), Sense::click());
    pressed(ui, r, &resp, 20.0);
    ui.painter().galley(pos2(r.left() + 12.0, r.center().y - g.size().y / 2.0), g, PRIMARY);
    resp.clicked()
}

// ---------- Symbole, gezeichnet statt aus einer Schrift ----------

fn chevron(p: &egui::Painter, c: egui::Pos2, color: Color32) {
    let s = Stroke::new(2.0, color);
    p.line_segment([pos2(c.x - 3.0, c.y - 6.0), pos2(c.x + 3.0, c.y)], s);
    p.line_segment([pos2(c.x + 3.0, c.y), pos2(c.x - 3.0, c.y + 6.0)], s);
}

fn arrow_back(p: &egui::Painter, c: egui::Pos2, color: Color32) {
    let s = Stroke::new(2.0, color);
    p.line_segment([pos2(c.x - 8.0, c.y), pos2(c.x + 8.0, c.y)], s);
    p.line_segment([pos2(c.x - 8.0, c.y), pos2(c.x - 1.0, c.y - 7.0)], s);
    p.line_segment([pos2(c.x - 8.0, c.y), pos2(c.x - 1.0, c.y + 7.0)], s);
}

fn cross(p: &egui::Painter, c: egui::Pos2, r: f32, color: Color32) {
    let s = Stroke::new(2.0, color);
    p.line_segment([pos2(c.x - r, c.y - r), pos2(c.x + r, c.y + r)], s);
    p.line_segment([pos2(c.x - r, c.y + r), pos2(c.x + r, c.y - r)], s);
}

fn check_mark(p: &egui::Painter, c: egui::Pos2, color: Color32) {
    let s = Stroke::new(2.0, color);
    p.line_segment([pos2(c.x - 5.0, c.y), pos2(c.x - 1.5, c.y + 3.5)], s);
    p.line_segment([pos2(c.x - 1.5, c.y + 3.5), pos2(c.x + 5.0, c.y - 4.0)], s);
}

/// Symbol „Einstellen“: drei Schieber
fn tune_icon(p: &egui::Painter, c: egui::Pos2, color: Color32) {
    let s = Stroke::new(2.0, color);
    for (dy, kx) in [(-6.0, 4.0), (0.0, -4.0), (6.0, 2.0)] {
        p.line_segment([pos2(c.x - 10.0, c.y + dy), pos2(c.x + 10.0, c.y + dy)], s);
        p.circle_filled(pos2(c.x + kx, c.y + dy), 3.2, color);
    }
}

/// Android: die Systemschrift Roboto für das Menü verwenden
pub fn install_fonts(ctx: &egui::Context) {
    for path in ["/system/fonts/Roboto-Regular.ttf", "/system/fonts/RobotoStatic-Regular.ttf"] {
        if let Ok(data) = std::fs::read(path) {
            ctx.add_font(egui::epaint::text::FontInsert::new(
                "roboto",
                egui::FontData::from_owned(data),
                vec![egui::epaint::text::InsertFontFamily { family: egui::FontFamily::Proportional, priority: egui::epaint::text::FontPriority::Highest }],
            ));
            return;
        }
    }
}

/// Linien-Symbole für die Menüseiten, etwa 20 Punkte groß
fn page_icon(p: &egui::Painter, page: Page, c: egui::Pos2, color: Color32) {
    use std::f32::consts::{PI, TAU};
    let s = Stroke::new(1.8, color);
    let at = |r: f32, a: f32| pos2(c.x + r * a.cos(), c.y - r * a.sin());
    let arc = |r: f32, a0: f32, a1: f32| (0..=24).map(|i| at(r, a0 + (a1 - a0) * i as f32 / 24.0)).collect::<Vec<_>>();
    match page {
        Page::Mirror => {
            // Sechseck mit drei Spiegelachsen
            let hex: Vec<_> = (0..6).map(|i| at(9.0, i as f32 * TAU / 6.0)).collect();
            p.add(egui::Shape::closed_line(hex, s));
            for i in 0..3 {
                let a = i as f32 * TAU / 6.0 + PI / 6.0;
                p.line_segment([at(7.8, a), at(7.8, a + PI)], Stroke::new(1.2, color));
            }
        }
        Page::Motion => {
            // Kreispfeil
            p.add(egui::Shape::line(arc(8.0, 0.5, 0.5 + 1.65 * PI), s));
            let tip = at(8.0, 0.5);
            p.line_segment([tip, pos2(tip.x - 5.5, tip.y - 0.5)], s);
            p.line_segment([tip, pos2(tip.x + 0.5, tip.y - 5.5)], s);
        }
        Page::Picture => {
            // Auge
            let mut lid = arc(11.0, 0.62, PI - 0.62).into_iter().map(|q| pos2(q.x, q.y + 6.5)).collect::<Vec<_>>();
            lid.extend(arc(11.0, PI + 0.62, TAU - 0.62).into_iter().map(|q| pos2(q.x, q.y - 6.5)));
            p.add(egui::Shape::closed_line(lid, s));
            p.circle_filled(c, 3.2, color);
        }
        Page::Music => {
            // Achtelnote
            p.circle_filled(pos2(c.x - 3.5, c.y + 5.5), 3.6, color);
            p.line_segment([pos2(c.x - 0.2, c.y + 5.5), pos2(c.x - 0.2, c.y - 9.0)], s);
            p.add(egui::Shape::line(vec![pos2(c.x - 0.2, c.y - 9.0), pos2(c.x + 5.5, c.y - 5.5), pos2(c.x + 5.5, c.y - 1.5)], s));
        }
        Page::Equalizer => {
            // Balken verschiedener Höhe
            for (i, h) in [8.0, 15.0, 11.0, 5.0].iter().enumerate() {
                let x = c.x - 7.5 + i as f32 * 5.0;
                p.line_segment([pos2(x, c.y + 8.0), pos2(x, c.y + 8.0 - h)], Stroke::new(2.6, color));
            }
        }
        Page::Beat => {
            // Pulslinie
            let pts = [(-10.0, 1.0), (-5.0, 1.0), (-2.5, -7.0), (1.0, 8.0), (4.0, -2.0), (6.0, 1.0), (10.0, 1.0)];
            p.add(egui::Shape::line(pts.iter().map(|(x, y)| pos2(c.x + x, c.y + y)).collect(), s));
        }
        Page::Screen => {
            // Kontrast: halb gefüllter Kreis
            p.circle_stroke(c, 8.5, s);
            let half: Vec<_> = arc(8.5, -PI / 2.0, PI / 2.0);
            p.add(egui::Shape::convex_polygon(half, color, Stroke::NONE));
        }
        Page::Light => {
            // Sonne
            p.circle_stroke(c, 4.5, s);
            for i in 0..8 {
                let a = i as f32 * TAU / 8.0;
                p.line_segment([at(7.3, a), at(10.0, a)], s);
            }
        }
        Page::Pieces => {
            // Edelstein
            let pts = [(-9.0, -3.0), (-5.0, -8.0), (5.0, -8.0), (9.0, -3.0), (0.0, 9.0)];
            p.add(egui::Shape::closed_line(pts.iter().map(|(x, y)| pos2(c.x + x, c.y + y)).collect(), s));
            p.line_segment([pos2(c.x - 9.0, c.y - 3.0), pos2(c.x + 9.0, c.y - 3.0)], Stroke::new(1.2, color));
            p.add(egui::Shape::line(vec![pos2(c.x - 3.5, c.y - 3.0), pos2(c.x, c.y + 9.0), pos2(c.x + 3.5, c.y - 3.0)], Stroke::new(1.2, color)));
        }
        Page::Tilt => {
            // gekipptes Handy
            let (ca, sa) = (0.42f32.cos(), 0.42f32.sin());
            let rot = |x: f32, y: f32| pos2(c.x + ca * x - sa * y, c.y + sa * x + ca * y);
            p.add(egui::Shape::closed_line(vec![rot(-5.0, -9.0), rot(5.0, -9.0), rot(5.0, 9.0), rot(-5.0, 9.0)], s));
            p.line_segment([rot(-1.5, 6.5), rot(1.5, 6.5)], s);
        }
        Page::Presets | Page::Home => {
            // Stern
            let pts: Vec<_> = (0..10).map(|i| at(if i % 2 == 0 { 9.5 } else { 4.0 }, PI / 2.0 + i as f32 * TAU / 10.0)).collect();
            p.add(egui::Shape::closed_line(pts, s));
        }
    }
}
