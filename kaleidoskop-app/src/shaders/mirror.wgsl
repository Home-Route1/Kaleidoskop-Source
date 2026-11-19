// Blick ins Spiegelrohr: Für jeden Bildpunkt läuft ein Strahl vom Auge durch das Rohr zur Kammer.
// Die Spiegel stehen parallel zur Rohrachse; ihre Spiegelungen falten den Strahl in die Grundfläche
// zurück. Über das Höhenrelief der Glasteile läuft der Strahl schräg (Parallax Occlusion Mapping),
// darum verschieben sich hohe und tiefe Teile gegeneinander, wenn sich das Auge bewegt.
// Glanzlichter entstehen aus dem echten Blickwinkel auf die gespiegelte Oberfläche.

struct MirrorU {
    lines: array<vec4f, 4>, // Normale x, y, Abstand, frei
    res: vec4f,             // Breite, Höhe, Pixel je Kammerradius, Anzahl Spiegel
    att: vec4f,             // Reflexionsgrad rgb, Radius des Sichtfelds (2 Spiegel)
    eye: vec4f,             // Gucklochradius in Pixeln, Mip-Stufe, Weichheit je Spiegelung, Abtastungen
    view: vec4f,            // Auge x, y, Abstand Auge–Kammer, Raumtiefe
    glint: vec4f,           // Glanzstärke, Glanzexponent, Abstand fürs Zurückholen ins Gitter (0 = nie), frei
    lat: vec4f,             // Gitter des Musters: Verschiebungen b1 (xy), b2 (zw)
    lat_inv: vec4f,         // Umkehrmatrix dazu, zeilenweise
};

@group(0) @binding(0) var<uniform> m: MirrorU;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var cell: texture_2d<f32>;
@group(0) @binding(3) var geo: texture_2d<f32>;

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

struct Folded {
    p: vec2f,
    n: f32,
    e: f32,
    // Gesamte Spiegelung als affine Abbildung: q = m * p0 + t
    m: mat2x2f,
    t: vec2f,
};

fn edge_dist(p: vec2f) -> f32 {
    var e = 1e3;
    for (var i = 0; i < 4; i++) {
        if (i >= i32(m.res.w)) {
            break;
        }
        e = min(e, dot(m.lines[i].xy, p) - m.lines[i].z);
    }
    return e;
}

fn fold(p0: vec2f) -> Folded {
    var f: Folded;
    var p = p0;
    var n = 0.0;
    var mm = mat2x2f(1.0, 0.0, 0.0, 1.0);
    var t = vec2f(0.0);
    // Weit draußen erst um ganze Gitterabstände zur Mitte zurückholen (ändert das Muster nicht), dann spiegeln:
    // sonst bräuchte ein weit herausgezoomter Bildpunkt Dutzende Spiegelungen und Handy-GPUs kämen ins Stocken.
    // Dort hätte das Bild ohnehin 12 und mehr Spiegelungen, darum zählen sie als 12.
    if (m.glint.z > 0.0 && dot(p0, p0) > m.glint.z * m.glint.z) {
        let u = round(dot(m.lat_inv.xy, p0));
        let v = round(dot(m.lat_inv.zw, p0));
        let l = u * m.lat.xy + v * m.lat.zw;
        p = p0 - l;
        t = -l;
        n = 12.0;
    }
    let cnt = i32(m.res.w);
    for (var k = 0; k < 160; k++) {
        var hit = false;
        for (var i = 0; i < 4; i++) {
            if (i >= cnt) {
                break;
            }
            let l = m.lines[i];
            let s = dot(l.xy, p) - l.z;
            if (s < 0.0) {
                p -= 2.0 * s * l.xy;
                let r = mat2x2f(1.0 - 2.0 * l.x * l.x, -2.0 * l.x * l.y, -2.0 * l.x * l.y, 1.0 - 2.0 * l.y * l.y);
                mm = r * mm;
                t = r * t + 2.0 * l.z * l.xy;
                n += 1.0;
                hit = true;
            }
        }
        if (!hit) {
            break;
        }
    }
    f.p = p;
    f.n = n;
    f.e = edge_dist(p);
    f.m = mm;
    f.t = t;
    return f;
}

fn cell_uv(p: vec2f) -> vec2f {
    return vec2f(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
}

// Ein Strahl: `hit` = Auftreffpunkt auf der Mattscheibe (ungefaltet), `dir` = seitliche Bewegung je Tiefeneinheit
fn trace(f0: Folded, hit: vec2f, dir: vec2f, scale: f32) -> vec3f {
    var f = f0;
    f.p = f0.m * hit + f0.t;
    f.e = edge_dist(f.p);
    if (f.e < 0.0) {
        f = fold(hit);
    }
    // Licht- und Schärfeverlust je Spiegelung nur bis 12 Spiegelungen: weit herausgezoomt bleibt das Muster
    // bis an den Rand sichtbar, statt nach außen schwarz und verschwommen zu werden
    let lod = m.eye.y + min(f.n, 12.0) * m.eye.z;
    // Blickrichtung in der gespiegelten Kammer: Spiegelungen drehen sie mit
    // Blickwinkel am Bildrand deckeln, sonst werden die Seitenwände der Teile extrem lang gezogen
    let dlen = length(dir);
    let dir_c = dir * min(1.0, 0.75 / max(dlen, 1e-5));
    let dir_f = f.m * dir_c;
    let depth = m.view.w;
    var wall = 0.0;
    // Strahl über das Höhenrelief: von oben in festen Schritten absteigen, bis er die Oberfläche
    // trifft, dann zwischen den letzten beiden Schritten verfeinern (Parallax Occlusion Mapping)
    let hmax = 0.3 * depth;
    var q = f.p;
    var g = textureSampleLevel(geo, samp, cell_uv(q), lod);
    if (depth > 0.0) {
        // So viele Schritte, dass jeder höchstens etwa drei Bildpunkte weit reicht
        let steps = clamp(i32(length(dir_f) * hmax * scale * 0.33), 8, 40);
        var h_prev = hmax;
        var q_prev = f.p - dir_f * hmax;
        for (var i = 1; i <= steps; i++) {
            let h = hmax * (1.0 - f32(i) / f32(steps));
            q = f.p - dir_f * h;
            g = textureSampleLevel(geo, samp, cell_uv(q), lod);
            let surf = g.x * depth;
            if (surf >= h) {
                // Schnitt zwischen vorigem und diesem Schritt linear annähern
                let gp = textureSampleLevel(geo, samp, cell_uv(q_prev), lod).x * depth;
                let a = (h_prev - gp);
                let b = (surf - h);
                let t = clamp(a / max(a + b, 1e-5), 0.0, 1.0);
                let hh = mix(h_prev, h, t);
                q = f.p - dir_f * hh;
                g = textureSampleLevel(geo, samp, cell_uv(q), lod);
                // Liegt der Treffer deutlich unter der Oberfläche, traf der Strahl eine Seitenwand
                wall = smoothstep(0.004, 0.03, g.x * depth - hh);
                break;
            }
            h_prev = h;
            q_prev = q;
        }
    }
    var col = textureSampleLevel(cell, samp, cell_uv(q), lod).rgb;
    // Seitenwände eines Glasstücks wirken im Gegenlicht dunkler und satter
    col *= mix(vec3f(1.0), col / max(dot(col, vec3f(0.333)), 1e-3) * 0.45, wall * 0.75);

    // Umgebungsverdeckung: liegt ringsum Höheres, wirkt die Stelle wie eine Mulde und wird dunkler
    if (depth > 0.0) {
        let h0 = g.x * depth;
        var occ = 0.0;
        for (var i = 0; i < 6; i++) {
            let a = f32(i) * 1.0472;
            let r = 0.035 + 0.02 * f32(i & 1);
            let hn = textureSampleLevel(geo, samp, cell_uv(q + vec2f(cos(a), sin(a)) * r), lod + 1.0).x * depth;
            occ += clamp((hn - h0) / (r * 2.5), 0.0, 1.0);
        }
        col *= 1.0 - 0.45 * occ / 6.0;
    }

    // Glanzlichter: Raumlicht aus vier Richtungen, gespiegelt im echten Blickwinkel
    if (g.w > 0.0 && m.glint.x > 0.0) {
        let nl = g.yz;
        let n = vec3f(nl, sqrt(max(1.0 - dot(nl, nl), 0.0)));
        let v = normalize(vec3f(-dir_f, 1.0));
        var lights = array<vec3f, 4>(
            vec3f(0.78, 0.45, 0.42),
            vec3f(-0.58, 0.49, 0.64),
            vec3f(-0.32, -0.49, 0.81),
            vec3f(0.47, -0.67, 0.57),
        );
        var spec = 0.0;
        for (var i = 0; i < 4; i++) {
            spec += pow(max(dot(n, normalize(normalize(lights[i]) + v)), 0.0), m.glint.y);
        }
        let lum = max(dot(col, vec3f(0.333)), 1e-3);
        let tint = mix(vec3f(1.0), col / lum, 0.35);
        col += tint * spec * g.w * m.glint.x;
    }

    col *= pow(m.att.rgb, vec3f(min(f.n, 12.0)));
    // Feine Fugen, wo die Spiegel aneinanderstoßen
    col *= mix(0.62, 1.0, smoothstep(0.0, 1.3 / scale, f.e));
    return col;
}

@fragment
fn fs_mirror(in: FsOut) -> @location(0) vec4f {
    let fc = in.pos.xy;
    let c = 0.5 * m.res.xy;
    let scale = m.res.z;
    let ns = i32(m.eye.w);
    let eye = m.view.xy;
    let dist = m.view.z;
    // Abtastungen je Bildpunkt (1, 4, 9 oder 16): ein k×k-Raster, leicht gedreht gegen Treppen und Moiré
    let k = i32(round(sqrt(f32(ns))));
    let rot = mat2x2f(0.8944, 0.4472, -0.4472, 0.8944);
    // Bildpunkt → Blickrichtung; Auftreffpunkt auf der Mattscheibe vom Auge aus
    let center = vec2f(fc.x - c.x, c.y - fc.y) / scale;
    let fc0 = fold(eye + center);
    var acc = vec3f(0.0);
    for (var j = 0; j < 16; j++) {
        if (j >= ns) {
            break;
        }
        var o = vec2f(0.0);
        if (ns > 1) {
            let g = (vec2f(f32(j % k), f32(j / k)) + 0.5) / f32(k) - 0.5;
            o = rot * g;
        }
        let p0 = center + vec2f(o.x, -o.y) / scale;
        var col = trace(fc0, eye + p0, p0 / dist, scale);
        if (m.att.w > 0.0) {
            let r0 = length(p0);
            col *= mix(1.0, 0.62, smoothstep(0.86 * m.att.w, m.att.w, r0));
            col *= 1.0 - smoothstep(m.att.w - 2.0 / scale, m.att.w, r0);
        }
        acc += col;
    }
    acc /= f32(ns);
    if (m.eye.x > 0.0) {
        let d = length(fc - c);
        acc *= mix(1.0, 0.45, smoothstep(0.78 * m.eye.x, m.eye.x, d));
        acc *= 1.0 - smoothstep(m.eye.x - 1.5, m.eye.x + 0.5, d);
    }
    return vec4f(acc, 1.0);
}
