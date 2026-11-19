// Spiegeltunnel: leuchtende Ferne, Glasplättchen im Raum, glimmende Spiegelkanten, Glanzlichter.

struct TunnelU {
    view_proj: mat4x4f,
    cam: vec4f,    // Kamera xyz, Drehwinkel des Rohrs
    right: vec4f,  // Rechts-Vektor, tan(halber Bildwinkel) · Seitenverhältnis
    up: vec4f,     // Oben-Vektor, tan(halber Bildwinkel)
    fwd: vec4f,    // Blickrichtung, Nebelweite
    lines: array<vec4f, 4>,
    misc: vec4f,   // Anzahl Spiegel, Reflexionsgrad, Lichtstärke, Glanzstärke
    light: vec4f,  // Lichtfarbe rgb, Lichtkern
    mode: vec4f,   // dunkel (1) oder hell (0), Leuchtstärke, Farbsättigung, Zeit
    music: vec4f,  // Bässe, Mitten, Höhen, Schlag
    dof: vec4f,    // Fokusabstand, Blendenstärke
    trail: vec4f,  // Lichtspuren: Länge, Stärke, Grundspur; Blitzstärke
    cool: vec4f,   // Farbthema leise rgb, Lautheit
    hot: vec4f,    // Farbthema laut rgb, Stärke
    music2: vec4f, // Pegel links, rechts, Stereo-Stärke, Drop-Blitz
};

// Farbthema: leise Passagen ziehen die Farbe zur kühlen, laute zur heißen Themenfarbe
fn theme_color() -> vec3f {
    return mix(u.cool.rgb, u.hot.rgb, smoothstep(0.15, 0.85, u.cool.w));
}

fn apply_theme(c: vec3f) -> vec3f {
    let m = max(max(c.r, c.g), max(c.b, 1e-4));
    return mix(c, theme_color() * m, u.hot.w);
}

@group(0) @binding(0) var<uniform> u: TunnelU;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var maps_a: texture_2d_array<f32>;
@group(0) @binding(3) var maps_b: texture_2d_array<f32>;
@group(0) @binding(4) var maps_c: texture_2d_array<f32>;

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

fn fold_count(p0: vec2f) -> vec3f {
    var p = p0;
    var n = 0.0;
    let cnt = i32(u.misc.x);
    for (var k = 0; k < 64; k++) {
        var hit = false;
        for (var i = 0; i < 4; i++) {
            if (i >= cnt) {
                break;
            }
            let l = u.lines[i];
            let s = dot(l.xy, p) - l.z;
            if (s < 0.0) {
                p -= 2.0 * s * l.xy;
                n += 1.0;
                hit = true;
            }
        }
        if (!hit) {
            break;
        }
    }
    return vec3f(p, n);
}

// Ferne: am Ende des Rohrs leuchtet das Licht; zu den Seiten hin geht es in tiefes Violett über
@fragment
fn fs_bg(in: FsOut) -> @location(0) vec4f {
    let ndc = vec2f(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    let d = normalize(u.fwd.xyz + u.right.xyz * ndc.x * u.right.w + u.up.xyz * ndc.y * u.up.w);
    let center = pow(max(d.z, 0.0), 10.0);
    let halo = pow(max(d.z, 0.0), 7.0);
    if (u.mode.x > 0.5) {
        // Dunkler Raum: fast schwarz, ganz in der Ferne ein schwacher violetter Schimmer
        // Bei jedem Schlag blitzt die Ferne kurz auf
        let night = vec3f(0.004, 0.003, 0.012) + apply_theme(vec3f(0.05, 0.025, 0.12)) * halo * (1.0 + 2.0 * u.music.x)
            + apply_theme(vec3f(0.12, 0.08, 0.2)) * center * (0.5 * u.light.w / 1.4 + 3.0 * u.music.w);
        // Drop: die Ferne leuchtet in der Themenfarbe auf, zum Rand hin schwächer
        return vec4f(night + apply_theme(vec3f(1.0, 0.92, 1.0)) * u.music2.w * (0.15 + 0.85 * halo), 1.0);
    }
    let deep = apply_theme(vec3f(0.07, 0.05, 0.16));
    var col = mix(deep, u.light.rgb * 0.9, halo) * u.misc.z;
    col += u.light.rgb * center * u.light.w * 1.2;
    return vec4f(col + vec3f(u.music2.w), 1.0);
}

// ---------- Glasplättchen ----------

struct Card {
    @location(0) c: vec4f,
    @location(1) a: vec4f,
    @location(2) b: vec4f,
    @location(3) sig: vec4f,
    @location(4) life: vec4f,
};

struct COut {
    @builtin(position) pos: vec4f,
    @location(0) q: vec2f,
    @location(1) world: vec3f,
    @location(2) @interpolate(flat) att: f32,
    @location(3) @interpolate(flat) layer: f32,
    @location(4) @interpolate(flat) glint: f32,
    @location(5) @interpolate(flat) sig: vec3f,
    @location(6) @interpolate(flat) ax: vec3f,
    @location(7) @interpolate(flat) ay: vec3f,
    @location(8) @interpolate(flat) hh: f32,
    @location(9) @interpolate(flat) life: vec4f,
    // Schärfentiefe: Mip-Verschiebung für die Unschärfe, Helligkeitsausgleich
    @location(10) @interpolate(flat) blur: vec2f,
};

@vertex
fn vs_card(@builtin(vertex_index) vi: u32, card: Card) -> COut {
    var o: COut;
    // Unschärfekreis wie bei einer Kamera: wächst mit dem Abstand zur Fokusebene
    let dist = max(length(card.c.xyz - u.cam.xyz), 0.05);
    let coc = u.dof.y * abs(dist - u.dof.x) / dist;
    let size = max(length(card.a.xyz), length(card.b.xyz)) / dist;
    // Die Karte wächst um den Unschärfekreis; das Bild darin wird über die Mip-Stufen weich
    let grow = 1.0 + coc * 0.05 / max(size, 0.02);
    let e = min(grow, 1.45);
    let corner = vec2f(f32(vi & 1u) * 2.0 - 1.0, f32((vi >> 1u) & 1u) * 2.0 - 1.0) * e;
    let w = card.c.xyz + card.a.xyz * corner.x + card.b.xyz * corner.y;
    o.pos = u.view_proj * vec4f(w, 1.0);
    o.q = corner;
    o.blur = vec2f(min(log2(e) * 4.0 + coc * 2.2, 3.2), 1.0 / mix(1.0, e * e, 0.5));
    o.world = w;
    o.att = card.c.w;
    o.layer = card.a.w;
    o.glint = card.b.w;
    o.sig = card.sig.rgb;
    o.ax = normalize(card.a.xyz);
    o.ay = normalize(card.b.xyz);
    o.hh = card.sig.w;
    o.life = card.life;
    return o;
}

// Längliche Teile: Die Karte ist nur so hoch wie das Teil, die Karte im Atlas aber quadratisch
fn card_uv(q: vec2f, hh: f32) -> vec2f {
    return vec2f(q.x * 0.5 + 0.5, 0.5 - q.y * hh * 0.5);
}

struct Glass {
    cov: f32,
    t: vec3f,
    n: vec3f,
    fog: f32,
};

fn glass(in: COut) -> Glass {
    var gl: Glass;
    let layer = i32(in.layer + 0.5);
    let uv = card_uv(in.q, in.hh);
    let a = textureSampleBias(maps_a, samp, uv, layer, in.blur.x);
    let b = textureSampleBias(maps_b, samp, uv, layer, in.blur.x);
    let c = textureSampleBias(maps_c, samp, uv, layer, in.blur.x);
    // außerhalb der Karte (vergrößert für die Unschärfe) weich ausblenden, ohne eckige Ränder
    let r = max(abs(in.q.x), abs(in.q.y));
    gl.cov = a.w * (1.0 - smoothstep(0.92, 1.0 + 0.12 * in.blur.x, r)) * (1.0 - smoothstep(0.75, 1.0, length(in.q) / 1.45));
    // Farbe nach Dicke wie im klassischen Modus
    gl.t = a.rgb * exp(-in.sig * b.z);
    let nl = c.xy * 2.0 - 1.0;
    let nz = sqrt(max(1.0 - dot(nl, nl), 0.0));
    var n = normalize(in.ax * nl.x + in.ay * nl.y + cross(in.ax, in.ay) * nz);
    let v = u.cam.xyz - in.world;
    if (dot(n, v) < 0.0) {
        n = -n;
    }
    gl.n = n;
    // Ferne Teile verschwimmen im Licht
    gl.fog = exp(-length(v) / u.fwd.w);
    return gl;
}

@fragment
fn fs_card(in: COut) -> @location(0) vec4f {
    let gl = glass(in);
    if (gl.cov < 0.003) {
        discard;
    }
    // Von der Kante gesehene Plättchen wären nur dünne Striche: dort ausblenden
    let facing = smoothstep(0.08, 0.35, abs(dot(gl.n, normalize(u.cam.xyz - in.world))));
    // Plättchen direkt vor der Kamera ausblenden, bevor sie riesig werden
    let near = smoothstep(0.35, 1.4, length(u.cam.xyz - in.world));
    // Im hellen Tunnel zeigen sich Equalizer und Stereo als kräftigere Glasfarbe
    let side = dot(normalize(in.world - u.cam.xyz), u.right.xyz);
    let lr = mix(u.music2.x, u.music2.y, smoothstep(-0.35, 0.35, side));
    let k = min(gl.cov * gl.fog * facing * near * (1.0 + 0.8 * in.life.w) * mix(1.0, 0.5 + lr, u.music2.z), 1.0);
    // Farbthema auch im hellen Tunnel: die Glasfarbe wandert zur Themenfarbe, Helligkeit bleibt
    return vec4f(mix(vec3f(1.0), apply_theme(gl.t), k), 1.0);
}

// Dunkler Raum: Die Steine leuchten selbst in ihrer Glasfarbe; Kanten (Totalreflexion) besonders hell
@fragment
fn fs_card_glow(in: COut) -> @location(0) vec4f {
    let gl = glass(in);
    if (gl.cov < 0.003) {
        discard;
    }
    let layer = i32(in.layer + 0.5);
    let uv = card_uv(in.q, in.hh);
    let a = textureSampleBias(maps_a, samp, uv, layer, in.blur.x);
    let b = textureSampleBias(maps_b, samp, uv, layer, in.blur.x);
    let t = u.mode.w * in.life.y + in.life.x;
    // Farbton aus der Glasfarbe, Sättigung kräftig angehoben; er schimmert langsam zur Nachbarfarbe
    let mx = max(max(gl.t.r, gl.t.g), max(gl.t.b, 1e-3));
    var hue = pow(gl.t / mx, vec3f(u.mode.z));
    hue = mix(hue, hue.gbr, 0.18 * (0.5 + 0.5 * sin(t * 0.7)));
    hue = apply_theme(hue);
    let edge = clamp(1.0 - dot(a.rgb, vec3f(0.333)), 0.0, 1.0);
    let v = normalize(u.cam.xyz - in.world);
    let facing = abs(dot(gl.n, v));
    // Inneres Lichtspiel: Wellen laufen entlang der Lichtbrechung durch das Glas
    let wave = 0.5 + 0.5 * sin(dot(b.xy, vec2f(23.0, 17.0)) + b.z * 9.0 - t * 2.4);
    // Ein eigenes Licht kreist im Stein und streicht über Facetten und Prägung
    let lt = normalize(vec3f(cos(t * 1.3), sin(t * 1.3), 0.45));
    let sweep = pow(max(dot(gl.n, normalize(lt + v)), 0.0), 24.0) * (1.0 + 2.5 * u.music.z);
    // Eigener Puls, dazu Musik: Mitten lassen die Steine glühen, Schläge blitzen
    let pulse = (0.85 + 0.25 * sin(t * 1.7)) * (1.0 + 1.1 * u.music.y + 0.9 * u.music.w);
    // Innen leuchtet das Glas, an Kanten und flach gesehenen Flächen strahlt es auf
    let glow = (0.18 + 0.35 * wave + edge * 4.5 * (0.75 + 0.5 * wave) + pow(1.0 - facing, 3.0) * 0.8) * pulse + sweep * 2.2;
    let near = smoothstep(0.35, 1.4, length(u.cam.xyz - in.world));
    // Unscharfe Steine verteilen ihr Licht auf eine größere Fläche: weich glühende Lichtscheiben
    // Beim Pop zum Beat blitzt der Stein auf
    // Stereo: Steine links im Bild folgen dem linken Kanal, rechts dem rechten
    let side = dot(normalize(in.world - u.cam.xyz), u.right.xyz);
    let lr = mix(u.music2.x, u.music2.y, smoothstep(-0.35, 0.35, side));
    let stereo = mix(1.0, 0.35 + 1.4 * lr, u.music2.z);
    // Equalizer: der Stein glüht mit seinem Frequenzband; Drop-Blitz hellt alles auf
    let col = hue * glow * u.mode.y * in.att * in.blur.y * (1.0 + 1.6 * in.life.z * u.trail.w) * (1.0 + 1.8 * in.life.w) * stereo * (1.0 + 2.0 * u.music2.w);
    return vec4f(col * gl.cov * gl.fog * near, 0.0);
}

@fragment
fn fs_card_glint(in: COut) -> @location(0) vec4f {
    let gl = glass(in);
    if (gl.cov < 0.003 || in.glint <= 0.0) {
        discard;
    }
    let v = normalize(u.cam.xyz - in.world);
    var lights = array<vec3f, 4>(
        vec3f(0.6, 0.7, -0.4),
        vec3f(-0.7, 0.4, -0.6),
        vec3f(-0.2, -0.8, -0.5),
        vec3f(0.5, -0.5, 0.7),
    );
    var spec = 0.0;
    for (var i = 0; i < 4; i++) {
        spec += pow(max(dot(gl.n, normalize(normalize(lights[i]) + v)), 0.0), 160.0);
    }
    // Rand-Leuchten: flach gesehene Glasflächen spiegeln das Licht der Ferne
    let rim = pow(1.0 - abs(dot(gl.n, v)), 4.0) * 0.6;
    let tint = mix(vec3f(1.0), gl.t / max(dot(gl.t, vec3f(0.333)), 1e-3), 0.5);
    // Höhen (Hi-Hats, Becken) lassen die Glanzlichter funkeln
    // Scharfe Glanzlichter nur in der Fokusebene; unscharf zerfließen sie
    let col = tint * (spec * in.glint * u.misc.w * (1.0 + 3.0 * u.music.z) + rim) * u.light.rgb * in.blur.y / (1.0 + in.blur.x);
    let near = smoothstep(0.35, 1.4, length(u.cam.xyz - in.world));
    return vec4f(col * gl.cov * gl.fog * in.att * near, 0.0);
}

// ---------- Spiegelkanten: Linien entlang der Flugrichtung ----------

struct SOut {
    @builtin(position) pos: vec4f,
    @location(0) side: f32,
    @location(1) @interpolate(flat) att: f32,
    @location(2) dist: f32,
};

@vertex
fn vs_seam(@builtin(vertex_index) vi: u32, @location(0) p: vec4f) -> SOut {
    var o: SOut;
    let along = f32(vi & 1u);
    let side = f32((vi >> 1u) & 1u) * 2.0 - 1.0;
    let z = u.cam.z + 0.05 + along * 90.0;
    let base = vec3f(p.xy, z);
    let to_cam = normalize(u.cam.xyz - base);
    let s = normalize(cross(vec3f(0.0, 0.0, 1.0), to_cam));
    let w = base + s * side * 0.006;
    o.pos = u.view_proj * vec4f(w, 1.0);
    o.side = side;
    o.att = p.z;
    o.dist = along * 90.0;
    return o;
}

@fragment
fn fs_seam(in: SOut) -> @location(0) vec4f {
    let edge = 1.0 - abs(in.side);
    let fade = exp(-in.dist / u.fwd.w);
    // Warp: bei Schlägen und kräftigem Bass leuchten die Spiegelkanten auf
    let warp = 1.0 + 3.0 * u.music.x + 9.0 * u.music.w;
    return vec4f(apply_theme(u.light.rgb) * edge * 0.22 * in.att * fade * warp, 0.0);
}

// ---------- Lichtspuren: bei Bass-Schlägen zieht jeder Stein einen leuchtenden Streifen hinter sich ----------

struct TOut {
    @builtin(position) pos: vec4f,
    @location(0) st: vec2f, // entlang 0..1, quer -1..1
    @location(1) @interpolate(flat) col: vec3f,
};

fn trail_drive() -> f32 {
    return u.trail.z + u.music.w + 0.4 * u.music.x;
}

@vertex
fn vs_trail(@builtin(vertex_index) vi: u32, card: Card) -> TOut {
    var o: TOut;
    let along = f32(vi & 1u);
    let side = f32((vi >> 1u) & 1u) * 2.0 - 1.0;
    // Die Kamera fliegt nach vorn; der Streifen zeigt dorthin, wo der Stein eben noch war
    let len = u.trail.x * trail_drive();
    let base = card.c.xyz + vec3f(0.0, 0.0, len * along);
    let to_cam = normalize(u.cam.xyz - base);
    let sdir = normalize(cross(vec3f(0.0, 0.0, 1.0), to_cam) + vec3f(1e-5, 0.0, 0.0));
    let width = max(length(card.a.xyz), length(card.b.xyz)) * 0.32 * (1.0 - along * 0.75);
    o.pos = u.view_proj * vec4f(base + sdir * side * width, 1.0);
    o.st = vec2f(along, side);
    // Farbe des Steins, gesättigt wie sein Leuchten
    let t = exp(-card.sig.rgb);
    let hue = apply_theme(pow(t / max(max(t.r, t.g), max(t.b, 1e-3)), vec3f(u.mode.z)));
    let dist = length(card.c.xyz - u.cam.xyz);
    let fade = card.c.w * exp(-dist / u.fwd.w) * smoothstep(0.6, 1.8, dist);
    o.col = hue * fade * u.trail.y * min(trail_drive(), 1.5);
    return o;
}

@fragment
fn fs_trail(in: TOut) -> @location(0) vec4f {
    let across = pow(1.0 - abs(in.st.y), 2.0);
    let along = pow(1.0 - in.st.x, 1.5);
    return vec4f(in.col * across * along * 0.9, 0.0);
}
