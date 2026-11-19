use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::pieces::KIND_COUNT;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum Mirror {
    Tri60,
    Tri45,
    Tri30,
    Square,
    W60,
    W45,
    W36,
    W30,
}

impl Mirror {
    pub const ALL: [Mirror; 8] = [
        Mirror::Tri60,
        Mirror::Tri45,
        Mirror::Tri30,
        Mirror::Square,
        Mirror::W60,
        Mirror::W45,
        Mirror::W36,
        Mirror::W30,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Mirror::Tri60 => "3 Spiegel · 60° · 60° · 60°",
            Mirror::Tri45 => "3 Spiegel · 45° · 45° · 90°",
            Mirror::Tri30 => "3 Spiegel · 30° · 60° · 90°",
            Mirror::Square => "4 Spiegel · Quadrat",
            Mirror::W60 => "2 Spiegel · 60° · 6 Segmente",
            Mirror::W45 => "2 Spiegel · 45° · 8 Segmente",
            Mirror::W36 => "2 Spiegel · 36° · 10 Segmente",
            Mirror::W30 => "2 Spiegel · 30° · 12 Segmente",
        }
    }

    /// Nächstes Spiegelsystem; `tunnel_only` überspringt die 2-Spiegel-Optionen, die im Tunnel nicht gehen
    /// Nächstes Spiegelsystem für automatische Wechsel (Party, im Takt). Im Tunnel ohne das 30°-Dreieck:
    /// es erzeugt ein Vielfaches an Spiegelbildern, das Licht addiert sich zu Weiß und das Bild stockt.
    pub fn next_auto(self, tunnel: bool) -> Mirror {
        let n = self.next(false, tunnel);
        if tunnel && n == Mirror::Tri30 { n.next(false, true) } else { n }
    }

    pub fn next(self, back: bool, tunnel_only: bool) -> Mirror {
        let list: &[Mirror] = if tunnel_only { &Mirror::ALL[..4] } else { &Mirror::ALL };
        let n = list.len();
        let i = list.iter().position(|m| *m == self).unwrap_or(n - 1);
        list[if back { (i + n - 1) % n } else { (i + 1) % n }]
    }
}

/// Woher der Ton für die Musikeffekte kommt
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum Source {
    /// Was der Rechner gerade abspielt
    Playback,
    /// Was das Mikrofon hört
    Microphone,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum Chamber {
    Dry,
    Oil,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Settings {
    pub mirror: Mirror,
    pub chamber: Chamber,
    pub eyepiece: bool,
    pub auto_rotate: bool,
    /// Drehtempo der Objektkammer in rad/s
    pub speed: f32,
    /// Kantenlänge der Spiegelfläche als Anteil der kürzeren Bildschirmseite
    pub size: f32,
    /// Reflexionsgrad je Spiegelung
    pub reflectance: f32,
    /// Füllmenge der Kammer (Anteil der Fläche)
    pub fill: f32,
    /// Belichtung in Blendenstufen
    pub exposure: f32,
    /// Stärke des Lichtkerns hinter der Mattscheibe
    pub hotspot: f32,
    /// 0 = Tageslicht, 1 = Glühlampe
    pub warmth: f32,
    /// Überstrahlen heller Stellen
    pub glow: f32,
    /// Wie lebhaft die Teile fallen und rutschen
    pub liveliness: f32,
    pub motion_blur: bool,
    pub antialias: bool,
    pub kinds: [bool; KIND_COUNT],
    /// Räumliche Tiefe: Höhe der Glasteile über der Mattscheibe und Stärke der Parallaxe
    pub depth: f32,
    /// Der Blickpunkt schwebt langsam von selbst
    pub eye_drift: bool,
    /// Die Maus neigt den Blick ins Rohr
    pub mouse_look: bool,
    /// Spiegeltunnel statt klassischem Blick
    pub tunnel: bool,
    /// Fluggeschwindigkeit im Spiegeltunnel (Kammerradien je Sekunde)
    pub fly_speed: f32,
    /// Spiegeltunnel mit dunklem Raum und selbstleuchtenden Steinen
    pub tunnel_dark: bool,
    /// Auf die Musik reagieren, die der Rechner gerade abspielt
    pub music: bool,
    /// Empfindlichkeit der Musikreaktion
    pub music_sens: f32,
    /// Schärfentiefe im Spiegeltunnel (0 = alles scharf)
    pub dof: f32,
    /// Lichtspuren bei Bass-Schlägen: Stärke, Länge, Grundspur auch ohne Musik
    pub trails: f32,
    pub trail_len: f32,
    pub trail_base: f32,
    /// Farbthema nach Lautstärke: Stärke, Farbe für leise und für laute Passagen
    pub theme: f32,
    pub theme_cool: [f32; 3],
    pub theme_hot: [f32; 3],
    /// Wie stark die einzelnen Steine zum Beat tanzen
    pub dance: f32,
    /// Tonquelle für die Musikeffekte
    pub music_source: Source,

    /// Equalizer-Steine: jeder Stein reagiert auf sein eigenes Frequenzband
    pub eq_on: bool,
    pub eq_strength: f32,
    /// Anzahl der Frequenzbänder, auf die die Steine verteilt werden (8–32)
    pub eq_bands: u32,
    /// Zuordnung: nach Farbe (Rot = Bass … Violett = Höhen) statt nach Größe (groß = Bass)
    pub eq_by_color: bool,
    /// Kennlinie: unter 1 sanft, über 1 knackig
    pub eq_curve: f32,
    /// Frequenzgruppen (Kick, Bass, Stimme, Snare, Hi-Hats): an/aus und Verstärkung
    pub eq_groups: [bool; EQ_GROUPS],
    pub eq_group_gain: [f32; EQ_GROUPS],
    /// Nur die eingeschalteten Gruppen auf alle Steine verteilen (sonst bleiben die übrigen Steine ruhig)
    pub eq_spread: bool,

    /// Drehung im Takt der Musik
    pub beat_rot: bool,
    pub beat_rot_style: RotStyle,
    /// Winkel je Schlag in Grad
    pub beat_rot_deg: f32,
    /// Nur jeder n-te Schlag (1, 2, 4)
    pub beat_rot_div: u32,
    /// Musikalisch: wie stark laute Schläge weiter drehen als leise (0..1)
    pub rot_accent: f32,
    /// Musikalisch: Federung, 0 = setzt weich auf, 1 = schwingt deutlich nach
    pub rot_spring: f32,
    /// Musikalisch: wann die Drehrichtung wechselt
    pub rot_flip: RotFlip,
    /// Atmen: Grundtempo folgt der Lautstärke (0..1)
    pub rot_breath: f32,

    /// Drop-Erkennung: nach leiser Passage wird es laut
    pub drop_on: bool,
    pub drop_flash: f32,
    pub drop_scatter: bool,
    pub drop_refill: bool,

    /// Spiegelsystem wechselt mit der Musik
    pub auto_mirror: AutoMirror,

    /// Stereo: linker Kanal steuert die linke Bildhälfte, rechter die rechte
    pub stereo_on: bool,
    pub stereo_strength: f32,

    /// Tunnelflug im Takt: ein Abschnitt je n Schläge
    pub tempo_flight: bool,
    pub tempo_beats: u32,

    /// Lichtblitze und Pulse auf Schläge und Drops: Stärke (0 = keine) und Weichheit des Anstiegs
    pub flash_strength: f32,
    pub flash_soft: f32,

    /// OLED-Modus: echtes Schwarz und kräftigere Farben
    pub oled_on: bool,
    /// Wie stark dunkle Töne zu Schwarz werden (0..1)
    pub oled_black: f32,
    /// Farbkraft (0..1)
    pub oled_vivid: f32,
    /// Color-Boost (Desktop, nutzt OLED-Schalter, Schwarz und Farbkraft): Kontrast und Leuchten 0..1
    pub boost_contrast: f32,
    pub boost_glow: f32,

    /// Android: Neigen des Geräts lenkt Schwerkraft und Blick
    pub tilt_on: bool,
    pub tilt_strength: f32,

    /// Android: Jeder Ruck am Gerät schubst die Steine (Trägheit), Stärke 0..1
    pub jolt_on: bool,
    pub jolt_strength: f32,

    /// Schütteln startet eine kurze Party: Dauer in Sekunden, Empfindlichkeit 0..1
    pub party_on: bool,
    pub party_secs: f32,
    pub shake_sens: f32,

    /// Länge einer Videoaufnahme in Sekunden
    pub record_secs: f32,

    /// Equalizer-Anzeige am unteren Rand, solange Musik läuft: an/aus, Farben, Höhe (Anteil des Bildes)
    pub eq_bars: bool,
    pub eq_style: EqStyle,
    pub eq_height: f32,

    /// Terminal: Feinraster (Sechstel-Blöcke, 2 × 3 Bildpunkte je Zeichen) statt Halbblöcke (1 × 2)
    pub term_fine: bool,
    /// Terminal: Nachleuchten 0..1 (0 = aus): helle Stellen verlöschen weich
    pub term_glow: f32,
    /// Terminal: ruhiger Nebenbei-Modus (weniger Bilder/s, sanftere Reaktion, wenig Rechenlast)
    pub term_calm: bool,
    /// Terminal: angedeuteter 3D-Tunnel statt flachem Kaleidoskop
    pub term_tunnel: bool,
    /// Terminal: OLED-Modus (tiefes Schwarz, kräftige Farben; Stärke über oled_black und oled_vivid)
    pub term_oled: bool,
}

/// Wie die Drehung dem Takt folgt
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum RotStyle {
    /// Gleichmäßig, Tempo nach dem Takt
    Smooth,
    /// Ruck auf jeden Schlag, wie ein Uhrzeiger
    Ratchet,
    /// Musikalisch: Akzente, federndes Nachschwingen, Richtungswechsel nach Phrasen
    Musical,
    /// Auf jeden Schlag hin und her
    Swing,
}

/// Stil der Equalizer-Anzeige (B schaltet sie der Reihe nach durch und zuletzt aus)
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum EqStyle {
    /// Wie Cava: glatte Balken mit Farbverlauf von Nachtblau bis Orange, fallende Spitzen
    Cava,
    /// Hi-Fi mit Leuchtdioden: feine Striche, unten grün, oben rot, jeder Balken dunkel gefasst
    Led,
    /// Hi-Fi-Leuchtanzeige (Vakuum-Fluoreszenz) in Eisblau, mit Punkteskala
    Vfd,
    /// Regenbogen wie lolcat: jeder Balken in seiner Farbe, nach oben heller
    Rainbow,
    /// Spiegel: wächst von einer Mittellinie nach oben und unten, Neon wie auf einem Oszilloskop
    Mirror,
    /// Zwei analoge VU-Meter (links/rechts) mit Zeigern, hinterleuchteter Skala und roter Zone
    Vu,
    /// Zwei runde Neon-Instrumente: Leuchtring aus Segmenten, glühender Zeiger mit Lichtschweif,
    /// Spitzenmarke, Peak-Leuchte, dB-Anzeige und eine Lünette, die im Takt pulsiert
    VuNeon,
    /// Die beiden VU-Stile klein in der rechten unteren Ecke: verdecken weniger vom Kaleidoskop
    VuSmall,
    VuNeonSmall,
}

impl EqStyle {
    pub const ALL: [EqStyle; 9] = [
        EqStyle::Cava,
        EqStyle::Led,
        EqStyle::Vfd,
        EqStyle::Rainbow,
        EqStyle::Mirror,
        EqStyle::Vu,
        EqStyle::VuSmall,
        EqStyle::VuNeon,
        EqStyle::VuNeonSmall,
    ];

    pub fn label(self) -> &'static str {
        match self {
            EqStyle::Cava => "Cava",
            EqStyle::Led => "Hi-Fi LED",
            EqStyle::Vfd => "Hi-Fi blau",
            EqStyle::Rainbow => "Regenbogen",
            EqStyle::Mirror => "Spiegel",
            EqStyle::Vu => "VU-Meter",
            EqStyle::VuNeon => "VU Neon",
            EqStyle::VuSmall => "VU-Meter klein",
            EqStyle::VuNeonSmall => "VU Neon klein",
        }
    }
}

/// B: nächster Equalizer-Stil; nach dem letzten wird die Anzeige ausgeblendet, danach beginnt es von vorn
pub fn cycle_eq(on: &mut bool, style: &mut EqStyle) {
    let i = EqStyle::ALL.iter().position(|s| s == style).unwrap_or(0);
    if !*on {
        *on = true;
        *style = EqStyle::ALL[0];
    } else if i + 1 == EqStyle::ALL.len() {
        *on = false;
    } else {
        *style = EqStyle::ALL[i + 1];
    }
}

/// Wann die musikalische Drehung die Richtung wechselt
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum RotFlip {
    Never,
    Every8,
    Every16,
    OnDrop,
}

/// Frequenzgruppen für die Equalizer-Steine: Name, Frequenzbereich, Spektrumbänder (von, bis ausschließlich)
pub const EQ_GROUPS: usize = 5;
pub const EQ_GROUP_INFO: [(&str, &str, usize, usize); EQ_GROUPS] = [
    ("Kick & Sub-Bass", "30–100 Hz", 0, 6),
    ("Bass", "100–320 Hz", 6, 12),
    ("Stimme & Melodie", "0,3–3,3 kHz", 12, 24),
    ("Snare & Präsenz", "3,3–6 kHz", 24, 27),
    ("Hi-Hats & Becken", "6–16 kHz", 27, 32),
];

/// Wann das Spiegelsystem von selbst wechselt
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum AutoMirror {
    Off,
    OnDrop,
    Every16,
    Every32,
}

/// Eigene Voreinstellung: Name und alle Einstellungen
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Preset {
    pub name: String,
    pub settings: Settings,
}

const PRESETS_FILE: &str = "presets.json";

pub fn load_presets() -> Vec<Preset> {
    path(PRESETS_FILE)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_presets(list: &[Preset]) {
    let Some(p) = path(PRESETS_FILE) else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(s) = serde_json::to_string_pretty(list) {
        let _ = std::fs::write(p, s);
    }
}

/// Eingebaute Voreinstellungen
pub fn builtin_presets() -> Vec<Preset> {
    let base = Settings::default();
    // Leuchttunnel: dunkel belichtet, sonst überstrahlt alles weiß
    let dark = Settings { exposure: -2.0, hotspot: 4.0, glow: 0.0, reflectance: 0.82, size: 0.14, fill: 0.6, mouse_look: false, ..base.clone() };
    let chill = Settings {
        tunnel: true,
        tunnel_dark: true,
        chamber: Chamber::Oil,
        speed: 0.18,
        fly_speed: 0.5,
        liveliness: 0.7,
        dance: 0.5,
        trails: 0.4,
        theme: 0.7,
        theme_cool: THEMES[1].1,
        theme_hot: THEMES[1].2,
        beat_rot: true,
        beat_rot_style: RotStyle::Smooth,
        beat_rot_deg: 8.0,
        dof: 1.4,
        ..dark.clone()
    };
    let techno = Settings {
        tunnel: true,
        tunnel_dark: true,
        speed: 0.5,
        fly_speed: 1.6,
        liveliness: 1.8,
        dance: 1.8,
        trails: 2.0,
        trail_len: 2.0,
        theme: 0.6,
        theme_cool: THEMES[3].1,
        theme_hot: THEMES[3].2,
        eq_on: true,
        eq_strength: 1.6,
        eq_curve: 1.6,
        beat_rot: true,
        beat_rot_style: RotStyle::Musical,
        rot_accent: 0.9,
        rot_spring: 0.7,
        beat_rot_deg: 20.0,
        drop_on: true,
        drop_flash: 1.5,
        auto_mirror: AutoMirror::Every32,
        tempo_flight: true,
        dof: 0.6,
        ..dark.clone()
    };
    let classic = Settings { tunnel: false, eq_on: false, beat_rot: false, ..base.clone() };
    let neon = Settings {
        tunnel: true,
        tunnel_dark: true,
        eq_on: true,
        stereo_on: true,
        drop_on: true,
        beat_rot: true,
        beat_rot_style: RotStyle::Musical,
        rot_flip: RotFlip::OnDrop,
        rot_spring: 0.35,
        theme: 0.5,
        theme_cool: THEMES[0].1,
        theme_hot: THEMES[0].2,
        ..dark
    };
    vec![
        Preset { name: "Chillout".into(), settings: chill },
        Preset { name: "Techno".into(), settings: techno },
        Preset { name: "Klassisch".into(), settings: classic },
        Preset { name: "Neon".into(), settings: neon },
    ]
}

/// Voreinstellungen für das Farbthema: Name, leise, laut
pub const THEMES: [(&str, [f32; 3], [f32; 3]); 4] = [
    ("Eis/Feuer", [0.25, 0.35, 1.0], [1.0, 0.25, 0.45]),
    ("Ozean/Sonne", [0.05, 0.75, 0.85], [1.0, 0.75, 0.1]),
    ("Wald/Glut", [0.15, 0.85, 0.35], [1.0, 0.3, 0.05]),
    ("Neon", [0.6, 0.2, 1.0], [0.1, 1.0, 0.5]),
];

impl Default for Settings {
    fn default() -> Self {
        Settings {
            mirror: Mirror::Tri60,
            chamber: Chamber::Dry,
            eyepiece: false,
            auto_rotate: true,
            speed: 0.42,
            size: 0.5,
            reflectance: 0.94,
            fill: 0.85,
            exposure: 0.0,
            hotspot: 1.4,
            warmth: 0.1,
            glow: 0.14,
            liveliness: 1.25,
            motion_blur: true,
            antialias: false,
            kinds: [true; KIND_COUNT],
            depth: 1.0,
            eye_drift: true,
            mouse_look: true,
            tunnel: true,
            fly_speed: 0.9,
            tunnel_dark: true,
            music: true,
            music_sens: 1.0,
            dof: 1.0,
            trails: 1.0,
            trail_len: 1.0,
            trail_base: 0.0,
            theme: 0.4,
            theme_cool: THEMES[0].1,
            theme_hot: THEMES[0].2,
            dance: 1.0,
            music_source: Source::Playback,
            eq_on: true,
            eq_strength: 1.0,
            eq_bands: 16,
            eq_by_color: false,
            eq_curve: 1.2,
            eq_groups: [true; EQ_GROUPS],
            eq_group_gain: [1.0; EQ_GROUPS],
            eq_spread: false,
            beat_rot: false,
            beat_rot_style: RotStyle::Musical,
            beat_rot_deg: 15.0,
            rot_accent: 0.7,
            rot_spring: 0.5,
            rot_flip: RotFlip::Every16,
            rot_breath: 0.6,
            beat_rot_div: 1,
            drop_on: true,
            drop_flash: 1.0,
            drop_scatter: true,
            drop_refill: false,
            auto_mirror: AutoMirror::Off,
            stereo_on: true,
            stereo_strength: 0.8,
            tempo_flight: false,
            tempo_beats: 32,
            flash_strength: 0.6,
            flash_soft: 0.5,
            // Handys haben meist OLED-Bildschirme
            oled_on: true,
            oled_black: 0.5,
            oled_vivid: 1.0,
            boost_contrast: 0.5,
            boost_glow: 0.4,
            tilt_on: true,
            tilt_strength: 1.0,
            jolt_on: true,
            jolt_strength: 0.6,
            party_on: true,
            party_secs: 8.0,
            shake_sens: 0.5,
            record_secs: 30.0,
            eq_bars: true,
            eq_style: EqStyle::Cava,
            eq_height: 0.22,
            term_fine: true,
            term_glow: 0.35,
            term_calm: false,
            term_tunnel: false,
            term_oled: true,
        }
    }
}

static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Ordner für die Einstellungen festlegen (Android: privater Datenordner der App)
pub fn set_dir(dir: PathBuf) {
    let _ = DIR.set(dir);
}

fn path(file: &str) -> Option<PathBuf> {
    if let Some(d) = DIR.get() {
        return Some(d.join(file));
    }
    dirs::config_dir().map(|d| d.join("kaleidoskop").join(file))
}

impl Settings {
    pub fn load() -> Settings {
        Self::load_from("settings.json")
    }

    pub fn save(&self) {
        self.save_to("settings.json")
    }

    /// Eigene Datei je Programm: die Terminal-Version hat andere Bildgrößen als die Grafik-App
    /// Immer die farbstärkste Darstellung: OLED bzw. Color-Boost an mit voller Farbkraft, Tunnel dunkel und leuchtend.
    /// (Hell-Modus und Darstellung ohne OLED gibt es nicht mehr; auch alte Einstellungen und Voreinstellungen
    /// werden so angeglichen.)
    pub fn enforce_vivid(&mut self) {
        self.oled_on = true;
        self.oled_vivid = 1.0;
        self.tunnel_dark = true;
        self.term_oled = true;
    }

    pub fn load_from(file: &str) -> Settings {
        path(file)
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_to(&self, file: &str) {
        let Some(p) = path(file) else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, s);
        }
    }
}
