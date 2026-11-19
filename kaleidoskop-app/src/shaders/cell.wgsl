// Objektkammer: Lichtquelle hinter der Mattscheibe und die Glasteile davor.
// Koordinaten in Kammerradien, y nach oben. Die Kammertextur deckt [-1, 1]² ab.

struct Globals {
    cell: vec4f,      // cos, sin des Kammerwinkels, Winkel, Zeit
    light: vec4f,     // Lichtkern x, y, Stärke, Radius
    light_col: vec4f, // Lichtfarbe rgb, Grundhelligkeit
    params: vec4f,    // Gewicht je Teilbild, Brechungsstärke, Glanzstärke, Richtwirkung des Lichts
    half: vec4f,      // Halbvektor für Glanzlichter xyz, Glanzexponent
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var noise_tex: texture_2d<f32>;
// Aus Blender: A = durchgelassenes Licht rgb + Deckung, B = Ablenkung xy + Dicke, C = Oberflächenneigung xy
@group(0) @binding(3) var maps_a: texture_2d_array<f32>;
@group(0) @binding(4) var maps_b: texture_2d_array<f32>;
@group(0) @binding(5) var under: texture_2d<f32>;
@group(0) @binding(6) var maps_c: texture_2d_array<f32>;

const RW: f32 = 0.97;

struct FsOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FsOut {
    var o: FsOut;
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    o.pos = vec4f(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2f(x, 1.0 - y);
    return o;
}

fn cell_uv(p: vec2f) -> vec2f {
    return vec2f(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
}

// Licht, das durch die Mattscheibe an einem Punkt der Kammer ankommt
fn backlight(p: vec2f) -> vec3f {
    let r = length(p);
    let inside = 1.0 - smoothstep(RW - 0.004, RW, r);
    // Die Mattscheibe dreht sich mit der Kammer, die Lampe dahinter nicht
    let q = vec2f(g.cell.x * p.x + g.cell.y * p.y, -g.cell.y * p.x + g.cell.x * p.y);
    let n1 = textureSampleLevel(noise_tex, samp, q * 1.9 + 0.5, 0.0);
    let n2 = textureSampleLevel(noise_tex, samp, q * 0.37 + 0.21, 0.0);
    let grain = 1.0 + 0.07 * (n1.r - 0.5) + 0.12 * (n2.g - 0.5);
    let dust = 1.0 - 0.55 * n1.a;
    let dh = p - g.light.xy;
    let hot = g.light.z * exp(-dot(dh, dh) / (2.0 * g.light.w * g.light.w));
    let fall = 0.8 + 0.2 * (1.0 - r * r);
    return g.light_col.rgb * g.light_col.w * fall * (1.0 + hot) * grain * dust * inside;
}

// Nur die großen Helligkeitsunterschiede, für das Verhältnis bei der Lichtbrechung
fn backlight_coarse(p: vec2f) -> vec3f {
    let r = length(p);
    let inside = 1.0 - smoothstep(RW - 0.004, RW, r);
    let q = vec2f(g.cell.x * p.x + g.cell.y * p.y, -g.cell.y * p.x + g.cell.x * p.y);
    let n2 = textureSampleLevel(noise_tex, samp, q * 0.37 + 0.21, 0.0);
    let dh = p - g.light.xy;
    let hot = g.light.z * exp(-dot(dh, dh) / (2.0 * g.light.w * g.light.w));
    return vec3f((0.8 + 0.2 * (1.0 - r * r)) * (1.0 + hot) * (1.0 + 0.12 * (n2.g - 0.5)) * inside);
}

// Zwei Ziele: Farbe der Kammer und Geometrie der obersten Glasfläche
// (Höhe über der Mattscheibe, Neigung x, y, Glanzstärke) für Tiefe und Glanz im Spiegel-Shader
struct CellOut {
    @location(0) color: vec4f,
    @location(1) geo: vec4f,
};

@fragment
fn fs_backlight(in: FsOut) -> CellOut {
    let p = vec2f(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    var o: CellOut;
    o.color = vec4f(backlight(p), 1.0);
    o.geo = vec4f(0.0);
    return o;
}

// ---------- Glasteile ----------

struct Inst {
    @location(0) pr: vec4f,    // x, y, Winkel, Ausdehnung
    @location(1) sig: vec4f,   // Absorption rgb, Mattierung
    @location(2) sig2: vec4f,  // zweite Absorption (dichroitisch) rgb, Anteil
    @location(3) prm: vec4f,   // frei, Glanz, Ausdehnung, Kartenebene
    @location(4) prm2: vec4f,  // halbe Höhe der Zeichenfläche, frei, frei, Dispersion
};

struct POut {
    @builtin(position) pos: vec4f,
    @location(0) q: vec2f,
    @location(1) w: vec2f,
    @location(2) @interpolate(flat) rot: vec2f,
    @location(3) @interpolate(flat) sig: vec4f,
    @location(4) @interpolate(flat) sig2: vec4f,
    @location(5) @interpolate(flat) prm: vec4f,
    @location(6) @interpolate(flat) prm2: vec4f,
};

@vertex
fn vs_piece(@builtin(vertex_index) vi: u32, inst: Inst) -> POut {
    var o: POut;
    // Längliche Teile bekommen nur einen schmalen Streifen statt eines ganzen Quadrats
    let corner = vec2f(f32(vi & 1u) * 2.0 - 1.0, (f32((vi >> 1u) & 1u) * 2.0 - 1.0) * inst.prm2.x);
    let c = cos(inst.pr.z);
    let s = sin(inst.pr.z);
    let l = corner * inst.pr.w;
    let w = inst.pr.xy + vec2f(c * l.x - s * l.y, s * l.x + c * l.y);
    o.pos = vec4f(w, 0.0, 1.0);
    o.q = corner;
    o.w = w;
    o.rot = vec2f(c, s);
    o.sig = inst.sig;
    o.sig2 = inst.sig2;
    o.prm = inst.prm;
    o.prm2 = inst.prm2;
    return o;
}

fn rot2(r: vec2f, v: vec2f) -> vec2f {
    return vec2f(r.x * v.x - r.y * v.y, r.y * v.x + r.x * v.y);
}

struct Surf {
    cov: f32,
    light: vec3f,
    off: vec2f, // Ablenkung in Kammerkoordinaten
    h: f32,     // Dicke, 0..1
    n: vec3f,   // Oberflächennormale in Kammerkoordinaten
};

fn surface(in: POut) -> Surf {
    var s: Surf;
    let uv = vec2f(in.q.x * 0.5 + 0.5, 0.5 - in.q.y * 0.5);
    let layer = i32(in.prm.w + 0.5);
    let a = textureSample(maps_a, samp, uv, layer);
    let b = textureSample(maps_b, samp, uv, layer);
    let c = textureSample(maps_c, samp, uv, layer);
    s.light = a.rgb;
    s.cov = a.w;
    s.off = rot2(in.rot, b.xy) * in.prm.z;
    s.h = b.z;
    let nl = rot2(in.rot, c.xy * 2.0 - 1.0);
    s.n = vec3f(nl, sqrt(max(1.0 - dot(nl, nl), 0.0)));
    return s;
}

// Farbe nach Dicke (Beer-Lambert); dichroitisches Glas wechselt den Farbton mit dem Winkel
fn tint(in: POut, s: Surf) -> vec3f {
    var sigma = in.sig.rgb;
    if (in.sig2.w > 0.0) {
        let ld = normalize(g.light.xy - in.w + vec2f(-0.35, 0.5));
        let ph = dot(s.n.xy, ld) * 9.0 + s.h * 4.0 + dot(in.rot, vec2f(1.3, 0.7)) * 1.5;
        sigma = mix(sigma, in.sig2.rgb, in.sig2.w * (0.5 + 0.5 * sin(ph)));
    }
    return exp(-sigma * s.h);
}

// Untere Schicht: Glas filtert das Licht, die Farben mischen sich subtraktiv
// Höhe der Glasoberfläche: Schicht (prm.x) plus Relief aus der Blender-Dicke
fn geometry(in: POut, s: Surf) -> vec4f {
    return vec4f(in.prm.x + s.h * in.prm.z * 0.6, s.n.x, s.n.y, in.prm.y);
}

@fragment
fn fs_mul(in: POut) -> CellOut {
    let s = surface(in);
    if (s.cov < 0.003) {
        discard;
    }
    let b0 = max(backlight_coarse(in.w), vec3f(1e-3));
    let ratio = clamp(backlight_coarse(in.w + s.off * g.params.y) / b0, vec3f(0.0), vec3f(4.0));
    let r = mix(ratio, vec3f(1.0), in.sig.w);
    var m = mix(vec3f(1.0), s.light * tint(in, s) * r, s.cov);
    m = pow(max(m, vec3f(1e-4)), vec3f(g.params.x));
    var o: CellOut;
    o.color = vec4f(m, 1.0);
    o.geo = geometry(in, s);
    return o;
}

// Oberste Schicht: das Glas bricht das Bild aller Teile darunter, wie in Blender berechnet
@fragment
fn fs_top(in: POut) -> CellOut {
    let s = surface(in);
    if (s.cov < 0.003) {
        discard;
    }
    let off = s.off * g.params.y;
    let base = textureSampleLevel(under, samp, cell_uv(in.w), 0.0).rgb;
    var seen = textureSampleLevel(under, samp, cell_uv(in.w + off), 0.0).rgb;
    let d = in.prm2.w;
    if (d > 0.0) {
        // Dispersion: Rot wird schwächer gebrochen als Blau, an Kanten entstehen Farbsäume
        seen.r = textureSampleLevel(under, samp, cell_uv(in.w + off * (1.0 - d)), 0.0).r;
        seen.b = textureSampleLevel(under, samp, cell_uv(in.w + off * (1.0 + d)), 0.0).b;
    }
    if (in.sig.w > 0.01) {
        let k = 0.012 * in.sig.w;
        let blur = (textureSampleLevel(under, samp, cell_uv(in.w + off + vec2f(k, 0.0)), 0.0).rgb
            + textureSampleLevel(under, samp, cell_uv(in.w + off - vec2f(k, 0.0)), 0.0).rgb
            + textureSampleLevel(under, samp, cell_uv(in.w + off + vec2f(0.0, k)), 0.0).rgb
            + textureSampleLevel(under, samp, cell_uv(in.w + off - vec2f(0.0, k)), 0.0).rgb) * 0.25;
        seen = mix(seen, blur, in.sig.w);
    }
    var o: CellOut;
    o.color = vec4f((s.light * tint(in, s) * seen - base) * s.cov * g.params.x, 0.0);
    o.geo = geometry(in, s);
    return o;
}

// Glanzlichter: Raumlicht aus mehreren Richtungen spiegelt sich in der Oberfläche.
// Die Normalen drehen sich mit dem Teil, darum blitzen Facetten beim Drehen nacheinander auf.
