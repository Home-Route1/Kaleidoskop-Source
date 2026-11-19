//! Die Kaleidoskop-App: Fenster, Eingabe, Menü und Ablauf; gemeinsam für Linux und Android.


use std::sync::Arc;
use std::time::Instant;

use egui_wgpu::wgpu;
use egui_winit::winit;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

use crate::render::{Frame, Renderer};
use crate::settings::{AutoMirror, Chamber, Preset, RotFlip, RotStyle, Settings};
use crate::sim::Sim;
use crate::{audio, pieces, ui};
#[cfg(not(target_os = "android"))]
use crate::settings;

fn seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1)
}

async fn gpu(surface: Option<&wgpu::Surface<'_>>, instance: &wgpu::Instance, features: wgpu::Features) -> (wgpu::Adapter, wgpu::Device, wgpu::Queue) {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            force_fallback_adapter: false,
            ..Default::default()
        })
        .await
        .expect("Keine passende Grafikkarte gefunden");
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("kaleidoskop"),
            required_features: features & adapter.features(),
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        })
        .await
        .expect("Grafikkarte konnte nicht geöffnet werden");
    (adapter, device, queue)
}

/// Drehung der Kammer: automatisch, mit der Maus gezogen oder per Pfeiltaste
#[derive(Default)]
struct Turn {
    dragging: bool,
    drag_angle: f32,
    drag_time: Option<Instant>,
    last_move: Option<Instant>,
    key: f32,
}

struct Gfx {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    manual_srgb: bool,
    /// Die Zeichenfläche erlaubt das Zurücklesen von Bildern (für Aufnahmen)
    can_record: bool,
}

pub struct App {
    windowed: bool,
    /// Mitlesen der gerade gespielten Musik; wird beim ersten Bedarf gestartet
    audio: Option<audio::Audio>,
    audio_tried: bool,
    /// Quelle, mit der `audio` gestartet wurde
    audio_source: audio::Source,
    started: Instant,
    settings: Settings,
    saved: Settings,
    last_save: Instant,
    sim: Sim,
    gfx: Option<Gfx>,
    turn: Turn,
    last_frame: Instant,
    cursor: (f32, f32),
    last_pointer: Instant,
    menu_on: bool,
    menu_rect: Option<egui::Rect>,
    shift: bool,
    ctrl: bool,
    /// Zoomen mit + und −: Richtung, solange die Taste gehalten wird (0 = keine), Haltedauer und Zielgröße,
    /// auf die die Bildgröße weich zugleitet
    zoom_dir: f32,
    zoom_hold: f32,
    zoom_target: Option<f32>,
    fps: f32,
    frames: u64,
    /// Finger, der gerade dreht
    touch_id: Option<u64>,
    /// Finger auf dem Bild (für zwei Finger: Größe ändern) und Finger, die im Menü begonnen haben
    fingers: std::collections::HashMap<u64, (f32, f32)>,
    menu_touches: std::collections::HashSet<u64>,
    /// Zwei Finger: Abstand und Bildgröße zu Beginn
    pinch: Option<(f32, f32)>,
    /// Equalizer-Anzeige: Balkenhöhen und Spitzen
    eq: crate::eqbars::Bars,
    /// Blickversatz durch Neigen (bleibt stehen, solange das Menü offen ist)
    tilt_look: [f32; 2],
    /// Party nach dem Schütteln: verbleibende und vergangene Zeit, eigener Takt, Drehrichtung, Spiegel davor
    party_left: f32,
    party_time: f32,
    party_beat: f32,
    party_env: f32,
    party_beats: u32,
    party_dir: f32,
    party_mirror: Option<crate::settings::Mirror>,
    /// Letzter Versuch, das Mikrofon zu öffnen (Android fragt zuerst nach der Erlaubnis)
    audio_retry: Instant,
    /// Gezählte Bass-Schläge (für „jeder n-te Schlag“ und den Spiegelwechsel)
    beats: u64,
    /// Drehung im Takt: aktueller Schwung aus den Schlägen und Richtung beim Pendeln
    rot_kick: f32,
    rot_sign: f32,
    /// Musikalische Drehung: Winkel, der der Feder noch fehlt, ihre Geschwindigkeit, Phrasenrichtung (±1) und weich nachgeführt
    rot_err: f32,
    rot_v: f32,
    rot_phrase: f32,
    rot_ease: f32,
    /// Eigene Voreinstellungen und der Name im Eingabefeld
    presets: Vec<Preset>,
    /// Touch-Menü im Android-Stil (auf Android immer, zum Testen mit KAL_TOUCH_UI)
    touch: Option<crate::touch_ui::TouchMenu>,
    preset_name: String,
    #[cfg(not(target_os = "android"))]
    recorder: Option<crate::record::Recorder>,
    /// Meldung zur Aufnahme fürs Menü
    record_msg: String,
    #[cfg(target_os = "android")]
    tilt: Option<crate::android::Tilt>,
    #[cfg(target_os = "android")]
    tilt_tried: bool,
    #[cfg(target_os = "android")]
    rotation: i32,
}

impl App {
    pub fn new(windowed: bool, lib: pieces::Library) -> App {
        let mut settings = Settings::load();
        // Tests: eingebaute Voreinstellung beim Start anwenden
        if let Ok(name) = std::env::var("KAL_TEST_PRESET") {
            if let Some(p) = crate::settings::builtin_presets().into_iter().find(|p| p.name == name) {
                settings = Settings { music: true, ..p.settings };
            }
        }
        let sim = Sim::new(&settings, seed(), lib);
        App {
            windowed,
            audio: None,
            audio_tried: false,
            audio_source: audio::Source::Playback,
            started: Instant::now(),
            saved: settings.clone(),
            settings,
            last_save: Instant::now(),
            sim,
            gfx: None,
            turn: Turn::default(),
            last_frame: Instant::now(),
            cursor: (0.0, 0.0),
            last_pointer: Instant::now(),
            menu_on: true,
            menu_rect: None,
            shift: false,
            ctrl: false,
            zoom_dir: 0.0,
            zoom_hold: 0.0,
            zoom_target: None,
            fps: 60.0,
            frames: 0,
            touch_id: None,
            fingers: Default::default(),
            menu_touches: Default::default(),
            pinch: None,
            eq: crate::eqbars::Bars::new(),
            tilt_look: [0.0; 2],
            party_left: 0.0,
            party_time: 0.0,
            party_beat: 0.0,
            party_env: 0.0,
            party_beats: 0,
            party_dir: 1.0,
            party_mirror: None,
            audio_retry: Instant::now(),
            beats: 0,
            rot_kick: 0.0,
            rot_sign: 1.0,
            rot_err: 0.0,
            rot_v: 0.0,
            rot_phrase: 1.0,
            rot_ease: 1.0,
            presets: crate::settings::load_presets(),
            touch: (cfg!(target_os = "android") || std::env::var_os("KAL_TOUCH_UI").is_some()).then(crate::touch_ui::TouchMenu::new),
            preset_name: String::new(),
            #[cfg(not(target_os = "android"))]
            recorder: None,
            record_msg: String::new(),
            #[cfg(target_os = "android")]
            tilt: None,
            #[cfg(target_os = "android")]
            tilt_tried: false,
            #[cfg(target_os = "android")]
            rotation: 0,
        }
    }

    fn update_omega(&mut self, dt: f32, now: Instant) {
        let omega = &mut self.sim.c.phys.omega;
        if self.turn.dragging || self.turn.key != 0.0 {
            self.rot_err = 0.0;
            self.rot_v = 0.0;
        }
        if self.turn.dragging {
            if self.turn.last_move.is_none_or(|t| now.duration_since(t).as_secs_f32() > 0.05) {
                *omega *= (-dt * 10.0).exp();
            }
        } else if self.turn.key != 0.0 {
            *omega += (self.turn.key * 0.9 - *omega) * (1.0 - (-dt * 3.0).exp());
        } else {
            let base = if self.settings.auto_rotate { self.settings.speed } else { 0.0 };
            let m = self.sim.music;
            let s = &self.settings;
            if s.beat_rot && m.active {
                // Drehung im Takt
                let dir = if s.speed >= 0.0 { 1.0 } else { -1.0 };
                let ang = s.beat_rot_deg.to_radians();
                let div = s.beat_rot_div.max(1) as u64;
                let fire = m.beat_event && self.beats % div == 0;
                const K: f32 = 8.0; // Schwung klingt mit 8/s ab; Fläche darunter = Winkel je Schlag
                // Atmen: laute Passagen drehen schneller, leise fast gar nicht; Bässe schieben mit
                let breathe = 1.0 + s.rot_breath * (0.15 + 1.7 * m.loud.powf(1.5) + 0.5 * m.bass - 1.0);
                // Richtungswechsel nach Phrasen oder beim Drop
                let flip = match s.rot_flip {
                    RotFlip::Never => false,
                    RotFlip::Every8 => m.beat_event && (self.beats + 1) % 8 == 0,
                    RotFlip::Every16 => m.beat_event && (self.beats + 1) % 16 == 0,
                    RotFlip::OnDrop => m.drop,
                };
                if s.beat_rot_style != RotStyle::Musical {
                    self.rot_err = 0.0;
                    self.rot_v = 0.0;
                }
                let target = match s.beat_rot_style {
                    RotStyle::Smooth => {
                        // Gleitend: Tempo nach dem Takt, atmet mit der Lautstärke, jeder Schlag gibt sanften Schub
                        let rate = if m.bpm > 0.0 { ang * m.bpm / 60.0 / div as f32 } else { base.abs() };
                        dir * (rate * breathe + ang * 3.0 * m.beat)
                    }
                    RotStyle::Musical => {
                        if flip {
                            self.rot_phrase = -self.rot_phrase;
                        }
                        self.rot_ease += (self.rot_phrase - self.rot_ease) * (1.0 - (-dt * 1.2).exp());
                        let sign = dir * self.rot_phrase;
                        let a = s.rot_accent.clamp(0.0, 1.0);
                        if fire {
                            // Kräftige Schläge drehen weiter als leise
                            self.rot_err += sign * ang * ((1.0 - a) + a * (0.3 + 1.7 * m.accent));
                        }
                        if m.hat_event {
                            // Hi-Hats dazwischen: kleines Zucken zurück
                            self.rot_err -= sign * ang * 0.18 * a;
                        }
                        // Feder: das Rad läuft dem Sollwinkel nach und schwingt je nach Federung über
                        let k = (std::f32::consts::TAU * 2.2).powi(2);
                        let zeta = 1.0 - 0.85 * s.rot_spring.clamp(0.0, 1.0);
                        let c = 2.0 * zeta * k.sqrt();
                        // in kleinen Schritten rechnen, damit es auch bei 30 Bildern/s stabil bleibt
                        let n = (dt / 0.005).ceil().max(1.0);
                        let h = dt / n;
                        for _ in 0..n as usize {
                            self.rot_v += (k * self.rot_err - c * self.rot_v) * h;
                            self.rot_err -= self.rot_v * h;
                        }
                        dir * self.rot_ease * base.abs() * breathe + self.rot_v
                    }
                    RotStyle::Ratchet => {
                        if fire {
                            self.rot_kick += dir * ang * K;
                        }
                        base * 0.15 + self.rot_kick
                    }
                    RotStyle::Swing => {
                        if fire {
                            self.rot_sign = -self.rot_sign;
                            self.rot_kick = self.rot_sign * ang * K;
                        }
                        self.rot_kick
                    }
                };
                self.rot_kick *= (-dt * K).exp();
                let follow = match s.beat_rot_style {
                    RotStyle::Smooth => 1.0 - (-dt * 2.0).exp(),
                    RotStyle::Musical => 1.0 - (-dt * 25.0).exp(),
                    _ => 1.0,
                };
                *omega += (target - *omega) * follow;
            } else {
                *omega += (base - *omega) * (1.0 - (-dt * 2.5).exp());
                if (base - *omega).abs() < 1e-4 {
                    *omega = base;
                }
            }
        }
    }

    /// Videoaufnahme starten (Linux); Ton aus der eingestellten Musikquelle
    fn start_recording(&mut self) {
        #[cfg(not(target_os = "android"))]
        {
            if self.recorder.as_ref().is_some_and(|r| r.recording()) {
                return;
            }
            let Some(g) = &self.gfx else { return };
            if !g.can_record {
                return;
            }
            let audio = self.settings.music.then_some(self.settings.music_source);
            match crate::record::Recorder::start(&g.device, g.config.width, g.config.height, g.config.format, self.settings.record_secs, audio) {
                Ok(r) => {
                    self.record_msg = "Aufnahme läuft …".into();
                    self.recorder = Some(r);
                }
                Err(e) => self.record_msg = e,
            }
        }
    }

    /// Musik-Ereignisse: Schläge zählen, Drops und automatischer Spiegelwechsel
    fn music_events(&mut self) {
        let m = self.sim.music;
        if std::env::var("KAL_TEST_LOG").is_ok_and(|v| v == "omega") {
            eprintln!("w {:.3} {:.3} {} {}", self.started.elapsed().as_secs_f32(), self.sim.c.phys.omega, m.beat_event as u8, m.hat_event as u8);
        } else if std::env::var_os("KAL_TEST_LOG").is_some() && (m.beat_event || m.drop) {
            eprintln!("t={:5.2} Schlag {} BPM {:.0} Drop {} L {:.2} R {:.2} omega {:.3} Spiegel {:?}", self.started.elapsed().as_secs_f32(), self.beats + 1, m.bpm, m.drop, m.left, m.right, self.sim.c.phys.omega, self.settings.mirror);
        }
        let s = &mut self.settings;
        let mut next_mirror = false;
        if m.beat_event {
            self.beats += 1;
            let every = match s.auto_mirror {
                AutoMirror::Every16 => 16,
                AutoMirror::Every32 => 32,
                _ => 0,
            };
            if every > 0 && self.beats % every == 0 {
                next_mirror = true;
            }
        }
        if m.drop && s.drop_on {
            self.sim.tunnel.flash_target = 0.6 * s.drop_flash;
            if s.drop_scatter {
                self.sim.shake();
            }
            if s.drop_refill {
                self.sim.refill(s);
            }
            if s.auto_mirror == AutoMirror::OnDrop {
                next_mirror = true;
            }
        }
        if next_mirror {
            s.mirror = s.mirror.next_auto(s.tunnel);
        }
    }

    fn toggle_fullscreen(&self) {
        if let Some(g) = &self.gfx {
            if g.window.fullscreen().is_some() {
                g.window.set_fullscreen(None);
            } else {
                g.window.set_fullscreen(Some(Fullscreen::Borderless(None)));
            }
        }
    }

    fn apply(&mut self, a: ui::Actions, el: &ActiveEventLoop) {
        if a.refill {
            self.sim.refill(&self.settings);
        }
        if a.shake {
            self.sim.shake();
        }
        if a.party {
            self.start_party();
        }
        if a.fullscreen {
            self.toggle_fullscreen();
        }
        if a.quit {
            self.settings.save();
            el.exit();
        }
    }

    fn redraw(&mut self, el: &ActiveEventLoop) {
        self.settings.enforce_vivid();
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.25);
        self.zoom_step(dt);
        self.last_frame = now;
        self.fps += (1.0 / dt.max(1e-4) - self.fps) * 0.05;
        self.frames += 1;
        if std::env::var_os("KAL_FPS").is_some() && self.frames % 120 == 0 {
            eprintln!("{:.1} Bilder/s", self.fps);
        }
        self.update_omega(dt, now);
        // Maus neigt den Blick: Position relativ zur Bildmitte, sanft nachgeführt; ruht die Maus, kehrt der Blick zurück
        let mut target = [0.0f32; 2];
        // (nicht auf dem Handy: dort würde jede Berührung des Menüs den Blick verschieben)
        if self.settings.mouse_look && self.touch.is_none() && !self.turn.dragging && now.duration_since(self.last_pointer).as_secs_f32() < 3.0 {
            if let Some(g) = &self.gfx {
                let size = g.window.inner_size();
                target = [
                    (self.cursor.0 / size.width.max(1) as f32 - 0.5) * 2.0,
                    -(self.cursor.1 / size.height.max(1) as f32 - 0.5) * 2.0,
                ];
            }
        }
        // Android: Neigen lenkt Schwerkraft (klassisch) und Blick (Tunnel)
        // Schütteln startet die Party
        #[cfg(target_os = "android")]
        {
            let s = &self.settings;
            if !s.tilt_on && !s.party_on && !s.jolt_on {
                // Sensoren abschalten spart Strom
                self.tilt = None;
                self.tilt_tried = false;
            } else if !self.tilt_tried {
                self.tilt_tried = true;
                self.tilt = crate::android::Tilt::new();
                self.rotation = crate::android::display_rotation();
            }
            // Während das Menü offen ist, bleibt das Bild stehen, auch wenn sich das Handy in der Hand bewegt
            let menu_open = self.touch.as_ref().is_some_and(|m| m.is_open());
            let mut party = false;
            if let Some(t) = &mut self.tilt {
                party = s.party_on && t.shaken(s.shake_sens);
                // Ruck: die Steine bleiben träge zurück (nicht während das Menü bedient wird)
                if let Some(a) = t.jolted() {
                    if s.jolt_on && !menu_open {
                        let v = crate::android::to_screen(a, self.rotation);
                        let n = (v[0] * v[0] + v[1] * v[1]).sqrt();
                        if n > 1e-3 {
                            let speed = (n / 12.0).min(2.5) * 1.6 * s.jolt_strength.clamp(0.0, 1.0);
                            self.sim.jolt([-v[0] / n * speed, -v[1] / n * speed]);
                        }
                    }
                }
                if s.tilt_on && !menu_open {
                    let up = crate::android::to_screen(t.read(), self.rotation);
                    let n = (up[0] * up[0] + up[1] * up[1] + up[2] * up[2]).sqrt().max(0.1);
                    let u = [up[0] / n, up[1] / n, up[2] / n];
                    // Schwerkraft zeigt entgegen „oben“; liegt das Gerät flach, wird sie in der Bildebene schwach
                    self.sim.tilt = Some([-u[0], -u[1]]);
                    self.tilt_look = [-u[0] * s.tilt_strength, (u[2] - 0.6) * s.tilt_strength];
                }
            }
            if !s.tilt_on || self.tilt.is_none() {
                self.sim.tilt = None;
                self.tilt_look = [0.0; 2];
            }
            if party {
                self.start_party();
            }
        }
        target[0] += self.tilt_look[0];
        target[1] += self.tilt_look[1];
        let k = 1.0 - (-dt * 3.0).exp();
        for i in 0..2 {
            self.sim.look[i] += (target[i] - self.sim.look[i]) * k;
        }
        // Musik: Pegel der gerade gespielten Musik, wenn die Reaktion eingeschaltet ist
        // Quelle gewechselt oder Musik ausgeschaltet: laufende Aufnahme beenden (Mikrofon wird freigegeben)
        if self.audio.is_some() && (!self.settings.music || self.audio_source != self.settings.music_source) {
            self.audio = None;
            self.audio_tried = false;
        }
        if cfg!(target_os = "android") && self.audio.is_none() && self.audio_tried && now.duration_since(self.audio_retry).as_secs_f32() > 2.0 {
            self.audio_tried = false;
        }
        if self.settings.music && self.audio.is_none() && !self.audio_tried {
            self.audio_retry = now;
            self.audio_tried = true;
            self.audio_source = self.settings.music_source;
            self.audio = audio::Audio::start(self.settings.music_source);
        }
        self.sim.music = match (&mut self.audio, self.settings.music) {
            (Some(a), true) => a.update(dt, self.settings.music_sens),
            _ => audio::Levels::default(),
        };
        if std::env::var_os("KAL_MUSIC_LOG").is_some() && self.frames % 30 == 0 {
            let m = self.sim.music;
            eprintln!("Quelle {:?}: aktiv {} Bass {:.2} Mitten {:.2} Höhen {:.2}", self.audio_source, m.active, m.bass, m.mid, m.high);
        }
        self.party_step(dt);
        self.music_events();
        let party = self.party_settings();
        self.sim.advance(party.as_ref().unwrap_or(&self.settings), dt);

        let Some(g) = self.gfx.as_mut() else { return };
        // Bei „nicht optimal“ erst dieses Bild zeigen und danach neu konfigurieren:
        // solange das Bild gehalten wird, darf die Zeichenfläche nicht umgestellt werden.
        let mut reconfigure = false;
        let frame = match g.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) => t,
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                reconfigure = true;
                t
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                g.surface.configure(&g.device, &g.config);
                return;
            }
            _ => return,
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let (w, h) = (g.config.width, g.config.height);
        let tunnel_mode = self.settings.tunnel;
        let es = party.as_ref().unwrap_or(&self.settings);
        let classic = (!tunnel_mode).then(|| self.sim.build(es, w, h, g.manual_srgb));
        let tunnel = tunnel_mode.then(|| self.sim.build_tunnel(es, w, h, g.manual_srgb));

        // Menü
        let idle = now.duration_since(self.last_pointer).as_secs_f32() > 3.5 && std::env::var_os("KAL_TEST_OPEN").is_none();
        let over_menu = self.menu_rect.is_some_and(|r| {
            let ppp = g.egui_ctx.pixels_per_point();
            r.contains(egui::pos2(self.cursor.0 / ppp, self.cursor.1 / ppp))
        });
        let show_menu = self.menu_on && (!idle || over_menu);
        g.window.set_cursor_visible(show_menu || self.turn.dragging);
        let raw = g.egui_state.take_egui_input(&g.window);
        let mut actions = ui::Actions::default();
        let mut rect = None;
        // Equalizer: 32 Balken, auf schmalen Handys 24
        // Ist ein Stil gewählt, steht die Anzeige immer da: ohne Ton in Ruhestellung, damit sie nicht plötzlich auftaucht
        let show_eq = self.settings.eq_bars;
        if show_eq {
            let width_pts = w as f32 / g.egui_ctx.pixels_per_point();
            self.eq.update(&self.sim.music.spectrum, ui::eq_count(self.settings.eq_style, width_pts), dt, false);
            self.eq.update_vu(self.sim.music.left, self.sim.music.right, self.sim.music.beat, dt);
        }
        let eq = &self.eq;
        let settings = &mut self.settings;
        #[cfg(not(target_os = "android"))]
        if let Some(r) = &self.recorder {
            self.record_msg = if r.recording() {
                format!("Aufnahme läuft: {:.0} / {:.0} s", r.elapsed(), settings.record_secs)
            } else {
                match *r.finished.lock().unwrap() {
                    None => "Video wird gespeichert …".into(),
                    Some(true) => format!("Gespeichert: {}", r.path),
                    Some(false) => "Aufnahme fehlgeschlagen (ffmpeg)".into(),
                }
            };
        }
        let info = ui::MenuInfo {
            fps: self.fps,
            music: self.sim.music,
            can_record: g.can_record,
            recording: !self.record_msg.is_empty() && !self.record_msg.starts_with("Gespeichert") && !self.record_msg.starts_with("Aufnahme fehl"),
            record_msg: self.record_msg.clone(),
        };
        let presets = &mut self.presets;
        let preset_name = &mut self.preset_name;
        // Touch: Knopf zum Öffnen nach jeder Berührung für drei Sekunden, und gleich nach dem Start
        let fab = now.duration_since(self.last_pointer).as_secs_f32() < 3.0 || self.started.elapsed().as_secs_f32() < 5.0;
        let touch = &mut self.touch;
        let out = g.egui_ctx.run_pass(raw, |ctx| {
            if show_eq {
                ui::paint_eq(ctx, eq, settings.eq_style, settings.eq_height);
            }
            if let Some(t) = touch {
                rect = t.show(ctx, settings, &mut actions, &info, presets, fab);
            } else if show_menu {
                rect = ui::menu(ctx, settings, &mut actions, &info, presets, preset_name);
            }
        });
        self.menu_rect = if self.touch.is_some() { rect } else { rect.or(if show_menu { None } else { self.menu_rect }) };
        g.egui_state.handle_platform_output(&g.window, out.platform_output);
        let prims = g.egui_ctx.tessellate(out.shapes, out.pixels_per_point);
        let sd = egui_wgpu::ScreenDescriptor { size_in_pixels: [w, h], pixels_per_point: out.pixels_per_point };
        for (id, deltas) in &out.textures_delta.set {
            for delta in deltas {
                g.egui_renderer.update_texture(&g.device, &g.queue, *id, delta);
            }
        }

        let mut enc = g.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        if let Some((globals, mirror, tone, view_rect)) = classic {
            g.renderer.render(&mut enc, &view, &Frame { globals, mirror, tone, lower: &self.sim.lower, top: &self.sim.top, glint: &self.sim.glint, view_rect });
        }
        if let Some((tu, tone)) = tunnel {
            g.renderer.render_tunnel(&mut enc, &view, &tu, &self.sim.tunnel.cards, &self.sim.tunnel.seam_inst, &tone);
        }
        // Aufnahme: das Bild vor dem Menü abgreifen
        #[cfg(not(target_os = "android"))]
        if let Some(r) = &mut self.recorder {
            r.capture(&mut enc, &frame.texture);
        }
        let cmds = g.egui_renderer.update_buffers(&g.device, &g.queue, &mut enc, &prims, &sd);
        {
            let mut p = enc
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                })
                .forget_lifetime();
            g.egui_renderer.render(&mut p, &prims, &sd);
        }
        g.queue.submit(cmds.into_iter().chain(std::iter::once(enc.finish())));
        #[cfg(not(target_os = "android"))]
        if let Some(r) = &mut self.recorder {
            r.after_submit(&g.device);
        }
        g.queue.present(frame);
        if reconfigure {
            g.surface.configure(&g.device, &g.config);
        }
        for id in &out.textures_delta.free {
            g.egui_renderer.free_texture(id);
        }
        if actions.record {
            self.start_recording();
        }
        if actions.presets_changed {
            crate::settings::save_presets(&self.presets);
        }
        self.apply(actions, el);

        if self.settings != self.saved && now.duration_since(self.last_save).as_secs_f32() > 1.5 {
            self.settings.save();
            self.saved = self.settings.clone();
            self.last_save = now;
        }
    }

    /// Bildgröße weich zum Zoomziel gleiten lassen; bei gehaltener Taste wandert das Ziel stetig (Faktor 2 je Sekunde)
    fn zoom_step(&mut self, dt: f32) {
        if self.zoom_dir != 0.0 {
            self.zoom_hold += dt;
            if self.zoom_hold > 0.3 {
                let t = self.zoom_target.unwrap_or(self.settings.size);
                self.zoom_target = Some((t * (self.zoom_dir * dt * std::f32::consts::LN_2).exp()).clamp(0.012, 1.2));
            }
        }
        if let Some(t) = self.zoom_target {
            let s = &mut self.settings.size;
            // im logarithmischen Maß gleiten: gleich schnell, egal ob groß oder klein
            let k = 1.0 - (-dt * 12.0).exp();
            *s = (s.ln() + (t.ln() - s.ln()) * k).exp();
            if self.zoom_dir == 0.0 && (*s / t - 1.0).abs() < 0.002 {
                *s = t;
                self.zoom_target = None;
            }
        }
    }

    fn key(&mut self, key: &Key, pressed: bool, el: &ActiveEventLoop) {
        let zoom_key = match key {
            Key::Character(c) if matches!(c.as_str(), "+" | "=") => 1.0,
            Key::Character(c) if c.as_str() == "-" => -1.0,
            _ => 0.0,
        };
        if !pressed {
            if matches!(key, Key::Named(NamedKey::ArrowLeft) | Key::Named(NamedKey::ArrowRight)) {
                self.turn.key = 0.0;
            }
            if zoom_key != 0.0 {
                self.zoom_dir = 0.0;
            }
            return;
        }
        // + und −: ein Druck gleitet um einen Schritt, Halten zoomt stetig (die Tastenwiederholung des Systems
        // wird dabei nicht mitgezählt, sonst raste es bei 25 Wiederholungen je Sekunde bis an den Anschlag)
        if zoom_key != 0.0 {
            if self.zoom_dir != zoom_key {
                self.zoom_dir = zoom_key;
                self.zoom_hold = 0.0;
                let from = self.zoom_target.unwrap_or(self.settings.size);
                self.zoom_target = Some((from * 1.15f32.powf(zoom_key)).clamp(0.012, 1.2));
            }
            return;
        }
        // Zurück-Taste (Android): erst das Menü, dann die App in den Hintergrund
        if matches!(key, Key::Named(NamedKey::BrowserBack | NamedKey::GoBack)) {
            if !self.touch.as_mut().is_some_and(|t| t.back()) {
                #[cfg(target_os = "android")]
                crate::android::move_to_back();
            }
            return;
        }
        let s = &mut self.settings;
        match key {
            Key::Named(NamedKey::Space) => s.auto_rotate = !s.auto_rotate,
            Key::Named(NamedKey::ArrowLeft) => self.turn.key = 1.0,
            Key::Named(NamedKey::ArrowRight) => self.turn.key = -1.0,
            Key::Named(NamedKey::Escape) => {
                if let Some(t) = &mut self.touch {
                    t.back();
                }
                if let Some(g) = &self.gfx {
                    if g.window.fullscreen().is_some() {
                        g.window.set_fullscreen(None);
                    }
                }
            }
            Key::Character(c) => match c.to_lowercase().as_str() {
                "f" => self.toggle_fullscreen(),
                "e" => s.eyepiece = !s.eyepiece,
                "t" => s.tunnel = !s.tunnel,
                "o" => s.chamber = if s.chamber == Chamber::Oil { Chamber::Dry } else { Chamber::Oil },
                "m" => s.mirror = s.mirror.next(self.shift, s.tunnel),
                "s" => self.sim.shake(),
                "n" => self.sim.refill(&self.settings),
                "h" => self.menu_on = !self.menu_on,
                "r" => self.start_recording(),
                "p" => self.start_party(),
                "b" => crate::settings::cycle_eq(&mut s.eq_bars, &mut s.eq_style),
                "q" => {
                    self.settings.save();
                    el.exit();
                }
                _ => {}
            },
            _ => {}
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let mut attrs = Window::default_attributes().with_title("Kaleidoskop");
        attrs = if self.windowed || cfg!(target_os = "android") {
            attrs.with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0))
        } else {
            attrs.with_fullscreen(Some(Fullscreen::Borderless(None)))
        };
        let window = Arc::new(el.create_window(attrs).expect("Fenster konnte nicht geöffnet werden"));
        // Auf Android darf nur eine Grafikschnittstelle das Fenster anbinden: zuerst Vulkan,
        // nur wenn das Gerät kein Vulkan kann, OpenGL ES
        let tries: &[wgpu::Backends] =
            if cfg!(target_os = "android") { &[wgpu::Backends::VULKAN, wgpu::Backends::GL] } else { &[wgpu::Backends::all()] };
        let mut found = None;
        for &backends in tries {
            let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
            desc.backends = backends;
            let instance = wgpu::Instance::new(desc);
            let Ok(surface) = instance.create_surface(window.clone()) else { continue };
            let ok = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                ..Default::default()
            }))
            .is_ok();
            if ok {
                found = Some((instance, surface));
                break;
            }
        }
        let (instance, surface) = found.expect("Keine passende Grafikschnittstelle gefunden");
        let (adapter, device, queue) = pollster::block_on(gpu(Some(&surface), &instance, wgpu::Features::empty()));
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .expect("Zeichenfläche wird nicht unterstützt");
        let caps = surface.get_capabilities(&adapter);
        if let Some(f) = caps.formats.iter().find(|f| f.is_srgb()) {
            config.format = *f;
        }
        let manual_srgb = !config.format.is_srgb();
        config.present_mode = wgpu::PresentMode::Fifo;
        config.desired_maximum_frame_latency = 2;
        let can_record = !cfg!(target_os = "android") && caps.usages.contains(wgpu::TextureUsages::COPY_SRC);
        if can_record {
            config.usage |= wgpu::TextureUsages::COPY_SRC;
        }
        surface.configure(&device, &config);
        let renderer = Renderer::new(&device, &queue, config.format, config.width, config.height, &self.sim.c.lib);
        let egui_ctx = egui::Context::default();
        if self.touch.is_some() {
            crate::touch_ui::install_fonts(&egui_ctx);
        }
        ui::style(&egui_ctx);
        if let Some(z) = std::env::var("KAL_TEST_ZOOM").ok().and_then(|v| v.parse::<f32>().ok()) {
            egui_ctx.set_zoom_factor(z);
        }
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            Some(device.limits().max_texture_dimension_2d as usize),
        );
        let egui_renderer = egui_wgpu::Renderer::new(&device, config.format, egui_wgpu::RendererOptions::default());
        self.gfx = Some(Gfx { window, surface, config, device, queue, renderer, egui_ctx, egui_state, egui_renderer, manual_srgb, can_record });
        self.last_frame = Instant::now();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(g) = self.gfx.as_mut() else { return };
        let resp = g.egui_state.on_window_event(&g.window, &event);
        let egui_pointer = g.egui_ctx.egui_wants_pointer_input() || g.egui_ctx.is_pointer_over_egui();
        let egui_keys = g.egui_ctx.egui_wants_keyboard_input();
        match event {
            WindowEvent::CloseRequested => {
                self.settings.save();
                el.exit();
            }
            WindowEvent::Resized(size) => {
                #[cfg(target_os = "android")]
                {
                    self.rotation = crate::android::display_rotation();
                }
                g.config.width = size.width.max(1);
                g.config.height = size.height.max(1);
                g.surface.configure(&g.device, &g.config);
                g.renderer.resize(g.config.width, g.config.height);
            }
            WindowEvent::RedrawRequested => self.redraw(el),
            WindowEvent::ModifiersChanged(m) => {
                self.shift = m.state().shift_key();
                self.ctrl = m.state().control_key();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if !egui_keys || !resp.consumed {
                    if !egui_keys {
                        self.key(&event.logical_key, event.state == ElementState::Pressed, el);
                    }
                }
            }
            WindowEvent::Touch(t) => {
                // Ein Finger dreht, zwei Finger ändern die Bildgröße. Berührungen des Menüs bewegen das Bild nicht,
                // ebenso keine, solange das Menü offen ist (Antippen daneben schließt es nur).
                let (x, y) = (t.location.x as f32, t.location.y as f32);
                match t.phase {
                    TouchPhase::Started => {
                        self.last_pointer = Instant::now();
                        let menu_open = self.touch.as_ref().is_some_and(|m| m.is_open());
                        if menu_open || egui_pointer || self.on_menu(x, y) {
                            self.menu_touches.insert(t.id);
                        } else {
                            self.fingers.insert(t.id, (x, y));
                            if self.fingers.len() == 2 {
                                self.turn.dragging = false;
                                self.touch_id = None;
                                self.pinch = Some((self.finger_dist(), self.settings.size));
                            } else if self.fingers.len() == 1 && self.pinch.is_none() {
                                self.touch_id = Some(t.id);
                                self.pointer_move(x, y);
                                self.pointer_down(false);
                            }
                        }
                    }
                    TouchPhase::Moved => {
                        if let Some(f) = self.fingers.get_mut(&t.id) {
                            *f = (x, y);
                            if let Some((d0, s0)) = self.pinch {
                                if self.fingers.len() >= 2 {
                                    self.settings.size = (s0 * self.finger_dist() / d0.max(1.0)).clamp(0.012, 1.2);
                                }
                            } else if self.touch_id == Some(t.id) {
                                self.pointer_move(x, y);
                            }
                        }
                        self.last_pointer = Instant::now();
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        self.menu_touches.remove(&t.id);
                        self.fingers.remove(&t.id);
                        if self.touch_id == Some(t.id) {
                            self.touch_id = None;
                            self.turn.dragging = false;
                        }
                        // Nach dem Zoomen erst wieder drehen, wenn alle Finger los sind
                        if self.fingers.is_empty() {
                            self.pinch = None;
                        }
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => self.pointer_move(position.x as f32, position.y as f32),
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                if state == ElementState::Pressed {
                    self.pointer_down(egui_pointer);
                } else {
                    self.turn.dragging = false;
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if !egui_pointer {
                    let d = match delta {
                        MouseScrollDelta::LineDelta(x, y) => (x + y) * 0.12,
                        MouseScrollDelta::PixelDelta(p) => (p.x + p.y) as f32 * 0.002,
                    };
                    if self.ctrl {
                        // Strg + Mausrad zoomt
                        let s = &mut self.settings;
                        s.size = (s.size * (1.0 + d.clamp(-0.5, 0.5) * 1.2)).clamp(0.012, 1.2);
                    } else {
                        let o = &mut self.sim.c.phys.omega;
                        *o = (*o - d).clamp(-4.0, 4.0);
                    }
                }
            }
            _ => {}
        }
    }

    #[cfg(target_os = "android")]
    fn suspended(&mut self, _el: &ActiveEventLoop) {
        // Android nimmt die Zeichenfläche weg (App im Hintergrund): Grafik freigeben, Einstellungen sichern
        self.settings.save();
        self.saved = self.settings.clone();
        self.gfx = None;
        self.audio = None;
        self.audio_tried = false;
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if let Some(t) = std::env::var("KAL_TEST_PARTY").ok().and_then(|v| v.parse::<f32>().ok()) {
            if self.party_mirror.is_none() && self.party_left <= 0.0 && self.started.elapsed().as_secs_f32() > t && self.party_time == 0.0 {
                self.start_party();
            }
        }
        #[cfg(not(target_os = "android"))]
        if let Some(t) = std::env::var("KAL_TEST_RECORD").ok().and_then(|v| v.parse::<f32>().ok()) {
            if self.recorder.is_none() && self.started.elapsed().as_secs_f32() > t {
                self.start_recording();
            }
        }
        if let Some(secs) = std::env::var("KAL_TEST_QUIT").ok().and_then(|v| v.parse::<f32>().ok()) {
            if self.started.elapsed().as_secs_f32() > secs {
                el.exit();
            }
        }
        if let Some(g) = &self.gfx {
            g.window.request_redraw();
        }
    }
}

impl App {
    fn window_center(&self) -> (f32, f32) {
        self.gfx.as_ref().map(|g| {
            let s = g.window.inner_size();
            (s.width as f32 / 2.0, s.height as f32 / 2.0)
        }).unwrap_or((0.0, 0.0))
    }

    /// Zeiger bewegt (Maus oder Finger): beim Ziehen dreht sich die Kammer mit
    fn pointer_move(&mut self, x: f32, y: f32) {
        self.cursor = (x, y);
        self.last_pointer = Instant::now();
        if !self.turn.dragging {
            return;
        }
        let (cx, cy) = self.window_center();
        let a = (-(y - cy)).atan2(x - cx);
        let mut da = a - self.turn.drag_angle;
        if da > std::f32::consts::PI {
            da -= std::f32::consts::TAU;
        }
        if da < -std::f32::consts::PI {
            da += std::f32::consts::TAU;
        }
        if ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() < 70.0 {
            da = 0.0;
        }
        let now = Instant::now();
        let dts = self.turn.drag_time.map(|t| now.duration_since(t).as_secs_f32()).unwrap_or(0.016).max(0.012);
        let w = (da / dts).clamp(-6.0, 6.0);
        let o = &mut self.sim.c.phys.omega;
        *o += (w - *o) * 0.4;
        self.turn.drag_angle = a;
        self.turn.drag_time = Some(now);
        self.turn.last_move = Some(now);
    }

    /// Liegt dieser Punkt (Pixel) auf dem Menü oder seinem Knopf?
    fn on_menu(&self, x: f32, y: f32) -> bool {
        let Some(g) = &self.gfx else { return false };
        let ppp = g.egui_ctx.pixels_per_point();
        self.menu_rect.is_some_and(|r| r.contains(egui::pos2(x / ppp, y / ppp)))
    }

    /// Abstand der ersten beiden Finger
    fn finger_dist(&self) -> f32 {
        let mut it = self.fingers.values();
        match (it.next(), it.next()) {
            (Some(a), Some(b)) => ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt(),
            _ => 1.0,
        }
    }

    /// Party: ein paar Sekunden lang alles auf einmal – Schwung, Farbwechsel, Lichtspuren, eigener Takt
    fn start_party(&mut self) {
        if self.party_left <= 0.0 {
            self.party_time = 0.0;
            self.party_beats = 0;
            self.party_beat = 0.0;
            self.party_mirror = Some(self.settings.mirror);
        }
        self.party_left = self.settings.party_secs.max(1.0);
        // Klassisch fliegen die Teile durcheinander; im Tunnel würden sie direkt vor die Kamera geworfen
        if !self.settings.tunnel {
            self.sim.shake();
        }
    }

    /// Party je Bild: Hüllkurve, eigener Takt ohne Musik, Spiegelwechsel, kräftiges Drehen
    fn party_step(&mut self, dt: f32) {
        if self.party_left <= 0.0 {
            return;
        }
        self.party_time += dt;
        self.party_left -= dt;
        let p = self.party_amount();
        let m = &mut self.sim.music;
        // Ohne Musik gibt die Party selbst den Takt vor (128 Schläge/min)
        let mut beat = m.beat_event;
        if !m.active {
            self.party_beat -= dt;
            if self.party_beat <= 0.0 {
                self.party_beat += 60.0 / 128.0;
                beat = true;
                self.party_env = 1.0;
            }
            self.party_env *= (-dt * 7.0).exp();
            m.active = true;
            m.beat_event = beat;
            m.accent = 1.0;
            m.bpm = 128.0;
            m.beat = m.beat.max(self.party_env * p);
            m.bass = m.bass.max((0.4 + 0.6 * self.party_env) * p);
            m.mid = m.mid.max(0.5 * p);
            m.high = m.high.max(0.4 * p);
            m.loud = m.loud.max(0.5 + 0.5 * p);
            for k in 0..crate::audio::SPEC {
                let w = 0.5 + 0.5 * (self.party_time * 6.0 + k as f32 * 0.7).sin();
                m.spectrum[k] = m.spectrum[k].max(p * (0.15 + 0.45 * w) * (0.6 + 0.4 * self.party_env));
            }
        }
        if beat {
            self.party_beats += 1;
            if self.party_beats % 8 == 0 {
                self.settings.mirror = self.settings.mirror.next_auto(self.settings.tunnel);
            }
            if self.party_beats % 4 == 0 {
                self.party_dir = -self.party_dir;
            }
        }
        let o = &mut self.sim.c.phys.omega;
        *o += (self.party_dir * 2.4 - *o) * p * (1.0 - (-dt * 4.0).exp());
        if self.party_left <= 0.0 {
            // Vorbei: der Spiegel von vorher kommt zurück
            if let Some(m) = self.party_mirror.take() {
                self.settings.mirror = m;
            }
        }
    }

    /// Wie stark die Party gerade ist: schnell rein, am Ende 1,5 s ausklingen
    fn party_amount(&self) -> f32 {
        if self.party_left <= 0.0 {
            return 0.0;
        }
        (self.party_time / 0.3).min(1.0) * (self.party_left / 1.5).clamp(0.0, 1.0)
    }

    /// Einstellungen für dieses Bild, solange die Party läuft (werden nicht gespeichert)
    fn party_settings(&self) -> Option<Settings> {
        let p = self.party_amount();
        if p <= 0.0 {
            return None;
        }
        let mut e = self.settings.clone();
        let lerp = |a: f32, b: f32| a + (b - a) * p;
        e.dance = lerp(e.dance, e.dance.max(1.6));
        // Lichtspuren und Flug nur mäßig verstärken: sonst addiert sich das Licht zu einer weißen Fläche
        e.trails = lerp(e.trails, e.trails.max(1.2));
        e.trail_base = lerp(e.trail_base, e.trail_base.max(0.15));
        e.liveliness = lerp(e.liveliness, 2.2);
        e.fly_speed *= 1.0 + 0.7 * p;
        e.eq_strength = lerp(e.eq_strength, e.eq_strength.max(1.2));
        // Farben wandern durch den Regenbogen
        e.theme = lerp(e.theme, 0.65);
        let hue = |h: f32| egui::ecolor::Hsva::new(h.rem_euclid(1.0), 1.0, 1.0, 1.0).to_rgb();
        let (hot, cool) = (hue(self.party_time * 0.23), hue(self.party_time * 0.23 + 0.5));
        for i in 0..3 {
            e.theme_hot[i] = lerp(e.theme_hot[i], hot[i]);
            e.theme_cool[i] = lerp(e.theme_cool[i], cool[i]);
        }
        Some(e)
    }

    /// Zeiger gedrückt: außerhalb des Menüs beginnt das Drehen
    fn pointer_down(&mut self, over_menu: bool) {
        self.last_pointer = Instant::now();
        if !over_menu {
            let (cx, cy) = self.window_center();
            self.turn.dragging = true;
            self.turn.drag_angle = (-(self.cursor.1 - cy)).atan2(self.cursor.0 - cx);
            self.turn.drag_time = Some(Instant::now());
        }
    }
}

#[cfg(not(target_os = "android"))]
/// Ohne Fenster rendern und Einzelbilder speichern (zum Testen und Vergleichen)
fn capture(args: &[String]) {
    let get = |name: &str, def: &str| -> String {
        args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| def.to_string())
    };
    let dir = get("--capture", "capture");
    let frames: u32 = get("--frames", "60").parse().unwrap_or(60);
    let fps: f32 = get("--fps", "30").parse().unwrap_or(30.0);
    let (w, h): (u32, u32) = {
        let s = get("--size", "1920x1080");
        let mut it = s.split('x').map(|v| v.parse().unwrap_or(1080));
        (it.next().unwrap_or(1920), it.next().unwrap_or(1080))
    };
    let every: u32 = get("--every", "1").parse().unwrap_or(1).max(1);
    let bench = args.iter().any(|a| a == "--bench");
    let mut settings = Settings::default();
    if let Some(m) = args.iter().position(|a| a == "--mirror").and_then(|i| args.get(i + 1)) {
        settings.mirror = match m.as_str() {
            "w60" => settings::Mirror::W60,
            "sq" => settings::Mirror::Square,
            _ => settings::Mirror::Tri60,
        };
    }
    if args.iter().any(|a| a == "--eye") {
        settings.eyepiece = true;
    }
    settings.tunnel = args.iter().any(|a| a == "--tunnel");
    if let Some(v) = std::env::var("KAL_TEST_TRAIL").ok().and_then(|v| v.parse::<f32>().ok()) {
        settings.trail_base = v;
        settings.trails = if v > 0.0 { 1.0 } else { 0.0 };
    }
    if args.iter().any(|a| a == "--noaa") {
        settings.antialias = false;
    }
    if args.iter().any(|a| a == "--noblur") {
        settings.motion_blur = false;
    }
    if args.iter().any(|a| a == "--oil") {
        settings.chamber = Chamber::Oil;
    }
    // Beliebige Einstellungen für Tests setzen, z. B. KAL_TEST_SET='{"eyepiece":true,"size":0.8}'
    if let Ok(js) = std::env::var("KAL_TEST_SET") {
        if let (Ok(mut base), Ok(patch)) = (serde_json::to_value(&settings), serde_json::from_str::<serde_json::Value>(&js)) {
            if let (Some(b), Some(p)) = (base.as_object_mut(), patch.as_object()) {
                for (k, v) in p {
                    b.insert(k.clone(), v.clone());
                }
            }
            settings = serde_json::from_value(base).unwrap_or(settings);
        }
    }
    let seed_v: u64 = get("--seed", "7").parse().unwrap_or(7);
    std::fs::create_dir_all(&dir).expect("Ordner für Aufnahmen");
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let profile = args.iter().any(|a| a == "--profile");
    let tsf = wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
    let (adapter, device, queue) = pollster::block_on(gpu(None, &instance, if profile { tsf } else { wgpu::Features::empty() }));
    eprintln!("Grafik: {}", adapter.get_info().name);
    let mut sim = Sim::new(&settings, seed_v, load_library());
    eprintln!("{} Teile in der Kammer", sim.c.phys.pieces.len());
    sim.c.phys.omega = settings.speed;
    let fmt = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = Renderer::new(&device, &queue, fmt, w, h, &sim.c.lib);
    let prof = (profile && device.features().contains(tsf)).then(|| {
        let qs = device.create_query_set(&wgpu::QuerySetDescriptor { label: None, ty: wgpu::QueryType::Timestamp, count: 8 });
        let resolve = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 64,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        (qs, resolve, read)
    });
    if let Some((qs, _, _)) = &prof {
        renderer.timestamps = Some(qs.clone());
    }
    let mut sums = [0f64; 7];
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: fmt,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let row = (w * 4).div_ceil(256) * 256;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let start = Instant::now();
    let mut t_sim = 0.0f32;
    let mut in_flight = std::collections::VecDeque::new();
    let live_test = std::env::var_os("KAL_TEST_LIVE").is_some();
    // Erzeugte Musik für Aufnahmen: Bassdrum im angegebenen Tempo, Hi-Hats, ein Akkord
    let test_raw: Option<Vec<f32>> = std::env::var("KAL_TEST_RAW").ok().and_then(|p| std::fs::read(p).ok()).map(|b| {
        b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    });
    let test_bpm: Option<f32> = std::env::var("KAL_TEST_BEAT").ok().and_then(|v| v.parse().ok());
    let mut test_audio = audio::Audio::offline();
    let mut noise = pieces::Rng::new(3);
    for i in 0..frames {
        if live_test {
            // Testablauf: Füllmenge senken, zwei Arten ab- und wieder anschalten
            match i {
                60 => settings.fill = 0.4,
                120 => {
                    settings.kinds[0] = false;
                    settings.kinds[5] = false;
                }
                180 => {
                    settings.fill = 0.85;
                    settings.kinds = [true; pieces::KIND_COUNT];
                }
                _ => {}
            }
            if i % 30 == 0 && settings.tunnel {
                let (stay, all) = sim.tunnel.counts();
                eprintln!("Bild {i:3}: Tunnel {stay} Steine (mit ausblendenden {all}), Füllmenge {:.2}, geriffelt an: {}", settings.fill, settings.kinds[0]);
            }
            if i % 30 == 0 && !settings.tunnel {
                let n = sim.c.phys.pieces.len();
                let off = sim.c.phys.pieces.iter().filter(|p| p.kind == pieces::Kind::Fluted || p.kind == pieces::Kind::Dichroic).count();
                eprintln!("Bild {i:3}: {n} Teile, davon geriffelt/dichroitisch {off}");
            }
        }
        let t0 = Instant::now();
        if let Some(raw) = &test_raw {
            // Aufgenommene echte Musik abspielen: die letzten 1024 Abtastwerte bis zu diesem Bild
            let end = ((i as f32 / fps) * 48_000.0) as usize;
            if end >= 1024 && end <= raw.len() {
                sim.music = test_audio.feed(&raw[end - 1024..end], 1.0 / fps, settings.music_sens);
                if i % 6 == 0 {
                    let m = sim.music;
                    eprintln!("t={:5.2}s Bass {:.2} Mitten {:.2} Höhen {:.2} Schlag {:.2}", i as f32 / fps, m.bass, m.mid, m.high, m.beat);
                }
            }
        } else if let Some(bpm) = test_bpm {
            let p = 60.0 / bpm;
            let now = i as f32 / fps;
            let buf: Vec<f32> = (0..1024)
                .map(|k| {
                    let tau = now - (1024 - k) as f32 / 48_000.0;
                    let ph = tau.rem_euclid(p);
                    let kick = (-ph * 16.0).exp() * (std::f32::consts::TAU * (50.0 + 60.0 * (-ph * 30.0).exp()) * ph).sin() * 0.9;
                    let hp = (tau + p * 0.5).rem_euclid(p * 0.5);
                    let hat = (-hp * 70.0).exp() * noise.range(-1.0, 1.0) * 0.25;
                    let chord = 0.08 * [220.0f32, 277.2, 329.6].iter().map(|f| (std::f32::consts::TAU * f * tau).sin()).sum::<f32>();
                    // laut, ab Sekunde 4 leise, ab Sekunde 9 wieder laut
                    let gain = if tau < 4.0 { 1.0 } else if tau < 9.0 { 0.1 } else { 1.0 };
                    (kick + hat + chord) * gain
                })
                .collect();
            sim.music = test_audio.feed(&buf, 1.0 / fps, settings.music_sens);
            if i % 10 == 0 {
                let m = sim.music;
                eprintln!("t={:5.2}s Bass {:.2} Mitten {:.2} Höhen {:.2} Schlag {:.2} Lautheit {:.2}", i as f32 / fps, m.bass, m.mid, m.high, m.beat, m.loud);
            }
        }
        sim.advance(&settings, 1.0 / fps);
        let classic = (!settings.tunnel).then(|| sim.build(&settings, w, h, false));
        let tunnel = settings.tunnel.then(|| sim.build_tunnel(&settings, w, h, false));
        t_sim += t0.elapsed().as_secs_f32();
        let mut enc = device.create_command_encoder(&Default::default());
        if let Some((globals, mirror, tone, view_rect)) = classic {
            renderer.render(&mut enc, &view, &Frame { globals, mirror, tone, lower: &sim.lower, top: &sim.top, glint: &sim.glint, view_rect });
        }
        if let Some((tu, tone)) = tunnel {
            renderer.render_tunnel(&mut enc, &view, &tu, &sim.tunnel.cards, &sim.tunnel.seam_inst, &tone);
        }
        if let Some((qs, resolve, read)) = &prof {
            enc.resolve_query_set(qs, 0..8, resolve, 0);
            enc.copy_buffer_to_buffer(resolve, 0, read, 0, 64);
        }
        let save = !bench && i % every == 0;
        if save {
            enc.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo { texture: &target, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) },
                },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
        }
        let idx = queue.submit(std::iter::once(enc.finish()));
        in_flight.push_back(idx);
        if let Some((_, _, read)) = &prof {
            read.map_async(wgpu::MapMode::Read, .., |_| {});
            device.poll(wgpu::PollType::wait_indefinitely()).expect("Grafik reagiert nicht");
            let t: Vec<u64> = bytemuck::cast_slice(&read.get_mapped_range(..).expect("Zeitwerte")).to_vec();
            read.unmap();
            let period = queue.get_timestamp_period() as f64;
            for k in 0..7 {
                sums[k] += (t[k + 1].saturating_sub(t[k])) as f64 * period / 1e6;
            }
        }
        if save {
            readback.map_async(wgpu::MapMode::Read, .., |_| {});
            device.poll(wgpu::PollType::wait_indefinitely()).expect("Grafik reagiert nicht");
            let data = readback.get_mapped_range(..).expect("Lesepuffer").to_vec();
            readback.unmap();
            let mut px = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                let o = (y * row) as usize;
                px.extend_from_slice(&data[o..o + (w * 4) as usize]);
            }
            let path = format!("{}/k_{:04}.png", dir, i / every);
            let file = std::io::BufWriter::new(std::fs::File::create(&path).expect("Bilddatei"));
            let mut enc = png::Encoder::new(file, w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().and_then(|mut wr| wr.write_image_data(&px)).expect("PNG schreiben");
        } else if in_flight.len() > 2 {
            // Wie in der App: bis zu zwei Bilder gleichzeitig in Arbeit, damit die Grafik nicht heruntertaktet
            let idx = in_flight.pop_front().unwrap();
            device
                .poll(wgpu::PollType::Wait { submission_index: Some(idx), timeout: None })
                .expect("Grafik reagiert nicht");
        }
    }
    device.poll(wgpu::PollType::wait_indefinitely()).expect("Grafik reagiert nicht");
    if prof.is_some() {
        let names = ["Licht + farbige Teile", "Kopie", "Klarteile + Glanz", "Mipmaps", "Spiegel", "Glühen", "Farbumwandlung"];
        for k in 0..7 {
            eprintln!("  {:<24} {:6.2} ms", names[k], sums[k] / frames as f64);
        }
        eprintln!("  {:<24} {:6.2} ms", "Grafik gesamt", sums.iter().sum::<f64>() / frames as f64);
    }
    let ms = start.elapsed().as_secs_f32() * 1000.0 / frames as f32;
    eprintln!("{frames} Bilder, {ms:.2} ms je Bild ({:.0} Bilder/s), davon Physik {:.2} ms", 1000.0 / ms, t_sim * 1000.0 / frames as f32);
}

#[cfg(not(target_os = "android"))]
fn load_library() -> pieces::Library {
    let Some(dir) = pieces::asset_dir() else {
        eprintln!("Die Glasteile (assets/pieces.json und pieces.bin) wurden nicht gefunden.");
        std::process::exit(1);
    };
    pieces::Library::load(&dir).unwrap_or_else(|e| {
        eprintln!("Die Glasteile konnten nicht geladen werden: {e}");
        std::process::exit(1);
    })
}

/// Ereignisschleife mit der App laufen lassen (Linux und Android)
pub fn run(event_loop: EventLoop<()>, windowed: bool, lib: pieces::Library) -> App {
    let mut app = App::new(windowed, lib);
    event_loop.run_app(&mut app).expect("App beendet mit Fehler");
    app.settings.save();
    app
}

#[cfg(not(target_os = "android"))]
pub fn main_desktop() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--capture" || a == "--bench") {
        capture(&args);
        return;
    }
    let event_loop = EventLoop::new().expect("Ereignisschleife");
    // Die App bis zum Beenden festhalten, damit sie nicht vorher aufgeräumt wird
    let _app = run(event_loop, args.iter().any(|a| a == "--fenster"), load_library());
    // Sofort beenden: Unter reinem Wayland stürzt das Aufräumen der Zwischenablage
    // (smithay-clipboard) sonst ab, nachdem die Verbindung zum Fenstersystem schon zu ist.
    std::process::exit(0);
}
