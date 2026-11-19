// Verkleinern und Weichzeichnen: Mipmap-Stufen der Kammer und das Überstrahlen (Bloom)

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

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

fn tap(uv: vec2f) -> vec3f {
    return textureSampleLevel(src, samp, uv, 0.0).rgb;
}

// 2×2-Mittel: ein bilinearer Abgriff genau zwischen vier Texeln
@fragment
fn fs_down(in: FsOut) -> @location(0) vec4f {
    return vec4f(tap(in.uv), 1.0);
}

// 13-Abgriff-Filter (wie in Call of Duty: Advanced Warfare), verhindert Treppen im Glühen
@fragment
fn fs_bloom_down(in: FsOut) -> @location(0) vec4f {
    let t = 1.0 / vec2f(textureDimensions(src));
    let uv = in.uv;
    let a = tap(uv + t * vec2f(-2.0, 2.0));
    let b = tap(uv + t * vec2f(0.0, 2.0));
    let c = tap(uv + t * vec2f(2.0, 2.0));
    let d = tap(uv + t * vec2f(-2.0, 0.0));
    let e = tap(uv);
    let f = tap(uv + t * vec2f(2.0, 0.0));
    let g = tap(uv + t * vec2f(-2.0, -2.0));
    let h = tap(uv + t * vec2f(0.0, -2.0));
    let i = tap(uv + t * vec2f(2.0, -2.0));
    let j = tap(uv + t * vec2f(-1.0, 1.0));
    let k = tap(uv + t * vec2f(1.0, 1.0));
    let l = tap(uv + t * vec2f(-1.0, -1.0));
    let m = tap(uv + t * vec2f(1.0, -1.0));
    var col = e * 0.125 + (a + c + g + i) * 0.03125 + (b + d + f + h) * 0.0625 + (j + k + l + m) * 0.125;
    col = min(col, vec3f(80.0));
    return vec4f(col, 1.0);
}

// Zeltfilter beim Hochskalieren, additiv auf die größere Stufe
@fragment
fn fs_bloom_up(in: FsOut) -> @location(0) vec4f {
    let t = 1.0 / vec2f(textureDimensions(src));
    let uv = in.uv;
    var col = tap(uv) * 4.0;
    col += (tap(uv + vec2f(t.x, 0.0)) + tap(uv - vec2f(t.x, 0.0)) + tap(uv + vec2f(0.0, t.y)) + tap(uv - vec2f(0.0, t.y))) * 2.0;
    col += tap(uv + t) + tap(uv - t) + tap(uv + vec2f(t.x, -t.y)) + tap(uv + vec2f(-t.x, t.y));
    return vec4f(col / 16.0, 1.0);
}
