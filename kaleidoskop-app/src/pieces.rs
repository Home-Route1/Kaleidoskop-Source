//! Glasteile: in Blender modelliert und mit Eevee gerendert (siehe ../blender).
//!
//! Je Teil liegen drei Karten vor: durchgelassenes Licht und Deckung, Ablenkung des Blicks
//! und Dicke, Neigung der Oberfläche. Die Farbe kommt erst hier dazu, abhängig von der Dicke.

use std::f32::consts::PI;
use std::path::{Path, PathBuf};

use serde::Deserialize;

pub const KIND_COUNT: usize = 11;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Fluted,
    Tube,
    Sequin,
    SoftDisc,
    Crystal,
    Dichroic,
    Cabochon,
    Cane,
    Rocaille,
    Shard,
    Drop,
}

impl Kind {
    pub const ALL: [Kind; KIND_COUNT] = [
        Kind::Fluted,
        Kind::Tube,
        Kind::Sequin,
        Kind::SoftDisc,
        Kind::Crystal,
        Kind::Dichroic,
        Kind::Cabochon,
        Kind::Cane,
        Kind::Rocaille,
        Kind::Shard,
        Kind::Drop,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Fluted => "Geriffeltes Farbglas",
            Kind::Tube => "Glasröhrchen",
            Kind::Sequin => "Stern-Pailletten",
            Kind::SoftDisc => "Mattierte Scheiben",
            Kind::Crystal => "Kristalle",
            Kind::Dichroic => "Dichroitisches Glas",
            Kind::Cabochon => "Glaslinsen",
            Kind::Cane => "Filigranstäbe",
            Kind::Rocaille => "Rocailles",
            Kind::Shard => "Bruchglas",
            Kind::Drop => "Glastropfen",
        }
    }

    fn from_name(s: &str) -> Option<Kind> {
        Some(match s {
            "fluted" => Kind::Fluted,
            "tube" => Kind::Tube,
            "sequin" => Kind::Sequin,
            "softdisc" => Kind::SoftDisc,
            "crystal" => Kind::Crystal,
            "dichroic" => Kind::Dichroic,
            "cabochon" => Kind::Cabochon,
            "cane" => Kind::Cane,
            "rocaille" => Kind::Rocaille,
            "shard" => Kind::Shard,
            "drop" => Kind::Drop,
            _ => return None,
        })
    }

    pub fn index(self) -> usize {
        Kind::ALL.iter().position(|k| *k == self).unwrap()
    }

    /// Teile in der obersten Schicht brechen das Bild der Teile darunter.
    pub fn top_layer(self) -> bool {
        matches!(self, Kind::Fluted | Kind::Crystal | Kind::Cabochon | Kind::Drop)
    }

    /// Anteil an der Füllung (nach Fläche)
    fn weight(self) -> f32 {
        match self {
            Kind::Fluted => 0.17,
            Kind::Tube => 0.1,
            Kind::Sequin => 0.09,
            Kind::SoftDisc => 0.07,
            Kind::Crystal => 0.1,
            Kind::Dichroic => 0.1,
            Kind::Cabochon => 0.06,
            Kind::Cane => 0.035,
            Kind::Rocaille => 0.03,
            Kind::Shard => 0.13,
            Kind::Drop => 0.07,
        }
    }

    /// Halbe Ausdehnung in Kammerradien
    fn ext_range(self) -> (f32, f32) {
        match self {
            Kind::Fluted => (0.2, 0.32),
            Kind::Tube => (0.13, 0.23),
            Kind::Sequin => (0.09, 0.14),
            Kind::SoftDisc => (0.12, 0.18),
            Kind::Crystal => (0.09, 0.14),
            Kind::Dichroic => (0.11, 0.19),
            Kind::Cabochon => (0.09, 0.14),
            Kind::Cane => (0.18, 0.28),
            Kind::Rocaille => (0.045, 0.065),
            Kind::Shard => (0.11, 0.2),
            Kind::Drop => (0.09, 0.15),
        }
    }
}

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next_u32(&mut self) -> u32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    }
    pub fn f(&mut self) -> f32 {
        self.next_u32() as f32 / 4_294_967_296.0
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
    pub fn pick<T: Copy>(&mut self, s: &[T]) -> T {
        s[self.next_u32() as usize % s.len()]
    }
}

pub struct Variant {
    pub kind: Kind,
    pub layer: u32,
    /// Umriss in normierten Koordinaten (Ausdehnung 1), für die Kollision
    pub hull: Vec<[f32; 2]>,
    /// Fläche im normierten Quadrat [-1,1]², für die Füllmenge
    pub area: f32,
    /// Halbe Höhe der Zeichenfläche: längliche Teile brauchen nur einen schmalen Streifen
    pub half_h: f32,
}

pub struct Library {
    pub size: u32,
    pub variants: Vec<Variant>,
    /// RGBA16F: Licht rgb, Deckung
    pub maps_a: Vec<u8>,
    /// RGBA16F: Ablenkung x, y, Dicke, frei
    pub maps_b: Vec<u8>,
    /// RG8: Neigung x, y
    pub maps_c: Vec<u8>,
}

#[derive(Deserialize)]
struct PackPiece {
    kind: String,
    hull: Vec<[f32; 2]>,
    half_h: f32,
    area: f32,
    offset: u64,
}

#[derive(Deserialize)]
struct Pack {
    size: u32,
    pieces: Vec<PackPiece>,
}

/// Ordner mit pieces.json und pieces.bin suchen: per KAL_ASSETS, im Arbeitsordner oder neben dem Programm
pub fn asset_dir() -> Option<PathBuf> {
    let mut cands = Vec::new();
    if let Some(p) = std::env::var_os("KAL_ASSETS") {
        cands.push(PathBuf::from(p));
    }
    cands.push(PathBuf::from("assets"));
    if let Ok(exe) = std::env::current_exe() {
        for up in exe.ancestors().skip(1).take(4) {
            cands.push(up.join("assets"));
        }
    }
    cands.into_iter().find(|d| d.join("pieces.json").exists() && d.join("pieces.bin").exists())
}

impl Library {
    pub fn load(dir: &Path) -> Result<Library, String> {
        let text = std::fs::read_to_string(dir.join("pieces.json")).map_err(|e| e.to_string())?;
        let bin = std::fs::read(dir.join("pieces.bin")).map_err(|e| e.to_string())?;
        Self::from_bytes(&text, &bin)
    }

    /// Aus bereits gelesenen Daten laden (Android: aus den App-Assets)
    pub fn from_bytes(text: &str, bin: &[u8]) -> Result<Library, String> {
        let pack: Pack = serde_json::from_str(text).map_err(|e| format!("pieces.json: {e}"))?;
        let n = (pack.size * pack.size) as usize;
        let (la, lb, lc) = (n * 8, n * 8, n * 2);
        let mut lib = Library { size: pack.size, variants: Vec::new(), maps_a: Vec::new(), maps_b: Vec::new(), maps_c: Vec::new() };
        for p in pack.pieces {
            let Some(kind) = Kind::from_name(&p.kind) else { continue };
            let o = p.offset as usize;
            if o + la + lb + lc > bin.len() {
                return Err("pieces.bin ist unvollständig".into());
            }
            lib.maps_a.extend_from_slice(&bin[o..o + la]);
            lib.maps_b.extend_from_slice(&bin[o + la..o + la + lb]);
            lib.maps_c.extend_from_slice(&bin[o + la + lb..o + la + lb + lc]);
            let layer = lib.variants.len() as u32;
            lib.variants.push(Variant { kind, layer, hull: p.hull, area: p.area, half_h: p.half_h.min(1.0) });
        }
        if lib.variants.is_empty() {
            return Err("keine Glasteile gefunden".into());
        }
        Ok(lib)
    }

    pub fn layers(&self) -> u32 {
        self.variants.len() as u32
    }
}

/// Farbe und Glanz eines einzelnen Teils
#[derive(Clone, Copy)]
pub struct Material {
    pub sigma: [f32; 3],
    pub sigma2: [f32; 3],
    pub dichroic: f32,
    pub frost: f32,
    pub glint: f32,
    pub dispersion: f32,
}

/// Absorption, so dass das Glas an der dicksten Stelle etwa die Farbe `c` hat (hoch `k`)
fn sigma(c: [f32; 3], k: f32) -> [f32; 3] {
    c.map(|v| -v.clamp(0.02, 1.0).ln() * k)
}

const VIVID: [[f32; 3]; 12] = [
    [0.92, 0.08, 0.2],  // Rubin
    [1.0, 0.42, 0.05],  // Orange
    [1.0, 0.72, 0.08],  // Bernstein
    [0.98, 0.9, 0.12],  // Zitrin
    [0.5, 0.92, 0.1],   // Hellgrün
    [0.06, 0.72, 0.36], // Smaragd
    [0.05, 0.78, 0.82], // Türkis
    [0.1, 0.5, 1.0],    // Himmelblau
    [0.14, 0.22, 0.95], // Kobalt
    [0.5, 0.18, 0.95],  // Violett
    [0.85, 0.12, 0.85], // Purpur
    [1.0, 0.25, 0.6],   // Magenta
];
const PASTEL: [[f32; 3]; 6] = [
    [0.35, 0.9, 0.95],
    [1.0, 0.5, 0.7],
    [1.0, 0.78, 0.35],
    [0.7, 0.95, 0.4],
    [0.72, 0.55, 1.0],
    [0.45, 0.65, 1.0],
];
const DICHRO: [([f32; 3], [f32; 3]); 5] = [
    ([0.2, 0.45, 1.0], [1.0, 0.75, 0.2]),
    ([0.95, 0.2, 0.8], [0.25, 0.95, 0.4]),
    ([0.2, 0.9, 0.95], [1.0, 0.35, 0.15]),
    ([0.55, 0.25, 1.0], [0.85, 1.0, 0.2]),
    ([1.0, 0.3, 0.3], [0.2, 0.8, 1.0]),
];

pub fn material(kind: Kind, rng: &mut Rng) -> Material {
    let mut m = Material { sigma: [0.0; 3], sigma2: [0.0; 3], dichroic: 0.0, frost: 0.0, glint: 0.8, dispersion: 0.0 };
    match kind {
        Kind::Fluted => {
            m.sigma = sigma(rng.pick(&PASTEL), 1.5);
            m.glint = 0.6;
        }
        Kind::Tube => m.sigma = sigma(rng.pick(&VIVID), 1.8),
        Kind::Sequin => {
            m.sigma = sigma(rng.pick(&VIVID), 1.6);
            m.glint = 3.0;
        }
        Kind::SoftDisc => {
            m.sigma = sigma(rng.pick(&VIVID), 1.5);
            m.frost = 0.7;
            m.glint = 0.0;
        }
        Kind::Crystal => {
            // Oberste Schicht: hell getönt, damit sie wie Lupen über den bunten Teilen wirken
            m.sigma = sigma(rng.pick(&PASTEL), 0.8);
            m.glint = 2.5;
            m.dispersion = 0.08;
        }
        Kind::Dichroic => {
            let (a, b) = rng.pick(&DICHRO);
            m.sigma = sigma(a, 1.8);
            m.sigma2 = sigma(b, 1.8);
            m.dichroic = 1.0;
            m.glint = 1.6;
        }
        Kind::Cabochon => {
            m.sigma = sigma(rng.pick(&PASTEL), 0.6);
            m.glint = 1.6;
            m.dispersion = 0.04;
        }
        Kind::Cane => m.sigma = sigma(rng.pick(&VIVID), 1.4),
        Kind::Rocaille => {
            m.sigma = sigma(rng.pick(&VIVID), 2.0);
            m.glint = 1.2;
        }
        Kind::Shard => {
            m.sigma = sigma(rng.pick(&VIVID), 1.6);
            m.glint = 1.2;
            m.dispersion = 0.03;
        }
        Kind::Drop => {
            m.sigma = sigma(rng.pick(&PASTEL), 0.6);
            m.glint = 1.8;
            m.dispersion = 0.03;
        }
    }
    m
}

/// Ein zu erzeugendes Teil: Variante, Größe, Material
pub struct Spawn {
    pub variant: usize,
    pub ext: f32,
    pub mat: Material,
}

/// Zielfläche einer Teileart bei gegebener Füllmenge (0, wenn abgeschaltet oder nicht vorhanden)
pub fn kind_target(lib: &Library, fill: f32, enabled: &[bool; KIND_COUNT], kind: Kind) -> f32 {
    let avail = |k: &Kind| enabled[k.index()] && lib.variants.iter().any(|v| v.kind == *k);
    if !avail(&kind) {
        return 0.0;
    }
    let wsum: f32 = Kind::ALL.iter().filter(|k| avail(k)).map(|k| k.weight()).sum();
    fill * PI * 0.97 * 0.97 * kind.weight() / wsum
}

/// Ein zufälliges Teil einer Art: Form, Größe, Farbe
pub fn spawn_one(lib: &Library, kind: Kind, rng: &mut Rng) -> Option<Spawn> {
    let vars: Vec<usize> = (0..lib.variants.len()).filter(|&i| lib.variants[i].kind == kind).collect();
    if vars.is_empty() {
        return None;
    }
    let (a, b) = kind.ext_range();
    Some(Spawn { variant: rng.pick(&vars), ext: rng.range(a, b), mat: material(kind, rng) })
}

pub fn plan_fill(lib: &Library, fill: f32, enabled: &[bool; KIND_COUNT], rng: &mut Rng) -> Vec<Spawn> {
    let kinds: Vec<Kind> = Kind::ALL
        .iter()
        .copied()
        .filter(|k| enabled[k.index()] && lib.variants.iter().any(|v| v.kind == *k))
        .collect();
    if kinds.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for kind in kinds {
        let target = kind_target(lib, fill, enabled, kind);
        let mut area = 0.0;
        while area < target {
            let Some(s) = spawn_one(lib, kind, rng) else { break };
            area += lib.variants[s.variant].area * s.ext * s.ext;
            out.push(s);
        }
    }
    out
}
