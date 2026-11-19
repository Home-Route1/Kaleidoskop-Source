// Vom berechneten Licht zum Bildschirm: Belichtung, Glühen, Farbumwandlung.

struct ToneU {
    v: vec4f,   // Belichtung, Glühen, Bildnummer, sRGB von Hand (1) oder durch die Hardware (0)
    eye: vec4f, // Guckloch-Radius in Pixeln (0 = aus), OLED: Schwarz, Farbkraft, an (1)
    boost: vec4f, // Color-Boost (Desktop): an (1), Kontrast, Leuchten, frei
    black: vec4f, // OLED/Color-Boost: schwarzer Hintergrund – Lichtfarbe rgb, an (1)
};

@group(0) @binding(0) var<uniform> t: ToneU;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var scene: texture_2d<f32>;
@group(0) @binding(3) var bloom: texture_2d<f32>;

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

// Khronos PBR Neutral: Farbton und Sättigung bleiben bis kurz vor Weiß erhalten,
// nur die hellsten Spitzen werden sanft abgefangen. So leuchtet farbiges Glas satt.
fn pbr_neutral(c0: vec3f) -> vec3f {
    let start = 0.76;
    let desat = 0.15;
    let x = min(c0.r, min(c0.g, c0.b));
    let offset = select(0.04, x - 6.25 * x * x, x < 0.08);
    var c = c0 - offset;
    let peak = max(c.r, max(c.g, c.b));
    if (peak < start) {
        return c;
    }
    let d = 1.0 - start;
    let new_peak = 1.0 - d * d / (peak + d - start);
    c *= new_peak / peak;
    let g = 1.0 - 1.0 / (desat * (peak - new_peak) + 1.0);
    return mix(c, vec3f(new_peak), g);
}

@fragment
fn fs_tone(in: FsOut) -> @location(0) vec4f {
    let hdr = textureSampleLevel(scene, samp, in.uv, 0.0).rgb;
    // Die Glühstufen werden beim Hochskalieren aufsummiert; hier wieder auf eine Stufe normiert
    let bl = textureSampleLevel(bloom, samp, in.uv, 0.0).rgb / 6.0;
    var c = mix(hdr, bl, t.v.y) * t.v.x;
    if (t.eye.x > 0.0) {
        // Rundes Guckloch mit dunklem Rand, wie beim Blick durchs Okular
        let size = vec2f(textureDimensions(scene));
        let d = length(in.uv * size - 0.5 * size);
        c *= mix(1.0, 0.45, smoothstep(0.78 * t.eye.x, t.eye.x, d));
        c *= 1.0 - smoothstep(t.eye.x - 1.5, t.eye.x + 0.5, d);
    }
    let oled = t.eye.w > 0.5;
    let boost = t.boost.x > 0.5;
    if (t.black.w > 0.5) {
        // Schwarzer Hintergrund: Lichtfarbe herausrechnen, dann den allen Farbanteilen gemeinsamen Weißanteil
        // abziehen – das Licht hinter den Gläsern fällt weg, nur ihre Farbe leuchtet auf Schwarz
        let n = c / max(t.black.rgb, vec3f(0.05));
        let w = min(n.r, min(n.g, n.b));
        c = max(n - vec3f(0.98 * w), vec3f(0.0)) * 1.5;
    }
    if (boost) {
        // Color-Boost: Lebendigkeit – blasse Farben gewinnen viel, schon satte nur wenig (kein Ausbrennen)
        let l = dot(c, vec3f(0.2126, 0.7152, 0.0722));
        let hi = max(c.r, max(c.g, c.b));
        let sat = (hi - min(c.r, min(c.g, c.b))) / max(hi, 1e-4);
        let k = 1.0 + t.eye.z * (0.5 + 1.6 * (1.0 - sat));
        c = max(vec3f(l) + (c - vec3f(l)) * k, vec3f(0.0));
    } else if (oled) {
        // Farbkraft: Abstand jeder Farbe vom Grau gleicher Helligkeit vergrößern
        let l = dot(c, vec3f(0.2126, 0.7152, 0.0722));
        c = max(vec3f(l) + (c - vec3f(l)) * (1.0 + 0.9 * t.eye.z), vec3f(0.0));
    }
    c = pbr_neutral(c);
    if (oled) {
        // Schwarzwert: schwache Schleier und dunkles Glimmen werden echtes Schwarz (OLED-Pixel aus)
        // Beim Color-Boost kräftiger, damit es auch auf einem LCD tief schwarz wirkt
        let b = select(0.012, 0.035, boost) * t.eye.y;
        c = max(c - vec3f(b), vec3f(0.0)) / (1.0 - b);
    }
    // Feines Rauschen gegen Farbstufen in weichen Verläufen; bei OLED nicht auf reinem Schwarz
    var n = fract(sin(dot(in.pos.xy + vec2f(t.v.z * 0.618, t.v.z * 0.382), vec2f(12.9898, 78.233))) * 43758.5453) - 0.5;
    if (oled) {
        n *= smoothstep(0.0, 0.003, max(c.r, max(c.g, c.b)));
    }
    var disp = pow(clamp(c, vec3f(0.0), vec3f(1.0)), vec3f(1.0 / 2.2));
    if (boost) {
        // Kontrast: S-Kurve im Bildschirmraum – Schatten tiefer, Mitten und Lichter knackiger
        disp = mix(disp, disp * disp * (3.0 - 2.0 * disp), 0.75 * t.boost.y);
    }
    disp += vec3f(n / 255.0);
    if (t.v.w > 0.5) {
        return vec4f(disp, 1.0);
    }
    return vec4f(pow(clamp(disp, vec3f(0.0), vec3f(1.0)), vec3f(2.2)), 1.0);
}
