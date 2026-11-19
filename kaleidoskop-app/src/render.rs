//! Grafik: Kammer (Licht + Glas) → Spiegel → Glühen → Farbumwandlung.

use bytemuck::{Pod, Zeroable};
use egui_wgpu::wgpu;

use crate::pieces::Library;
use crate::tunnel::{Card, Seam, TunnelU};

pub const CELL: u32 = 1536;
const CELL_MIPS: u32 = 5;
const BLOOM_MIPS: u32 = 6;
const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const NOISE: usize = 512;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct Instance {
    pub pr: [f32; 4],
    pub sig: [f32; 4],
    pub sig2: [f32; 4],
    pub prm: [f32; 4],
    pub prm2: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct Globals {
    pub cell: [f32; 4],
    pub light: [f32; 4],
    pub light_col: [f32; 4],
    pub params: [f32; 4],
    pub half: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct MirrorU {
    pub lines: [[f32; 4]; 4],
    pub res: [f32; 4],
    pub att: [f32; 4],
    pub eye: [f32; 4],
    /// Auge x, y (Kammerradien), Abstand Auge–Kammer, Raumtiefe
    pub view: [f32; 4],
    /// Glanzstärke, Glanzexponent, Abstand fürs Zurückholen ins Gitter (0 = nie), frei
    pub glint: [f32; 4],
    /// Gitter des Musters: Verschiebungen b1, b2 und die Umkehrmatrix (zeilenweise)
    pub lat: [f32; 4],
    pub lat_inv: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct ToneU {
    pub v: [f32; 4],
    /// Guckloch-Radius in Pixeln (0 = aus), OLED: Schwarz, Farbkraft, an (1)
    pub eye: [f32; 4],
    /// Color-Boost (Desktop): an (1), Kontrast, Leuchten, frei
    pub boost: [f32; 4],
    /// OLED/Color-Boost: schwarzer Hintergrund – Lichtfarbe rgb, an (1)
    pub black: [f32; 4],
}

pub struct Frame<'a> {
    pub globals: Globals,
    pub mirror: MirrorU,
    pub tone: ToneU,
    pub lower: &'a [Instance],
    pub top: &'a [Instance],
    pub glint: &'a [Instance],
    /// Teil der Kammer, den die Spiegel zeigen: x0, y0, x1, y1 in Kammerradien
    pub view_rect: [f32; 4],
}

struct Screen {
    width: u32,
    height: u32,
    scene_view: wgpu::TextureView,
    bloom_views: Vec<wgpu::TextureView>,
    bloom_down_bgs: Vec<wgpu::BindGroup>,
    bloom_up_bgs: Vec<wgpu::BindGroup>,
    tone_bg: wgpu::BindGroup,
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    cell: wgpu::Texture,
    cell_mip_views: Vec<wgpu::TextureView>,
    /// Höhe, Neigung x, y und Glanzstärke der obersten Glasfläche je Kammerpunkt
    geo_mip_views: Vec<wgpu::TextureView>,
    geo_down_bgs: Vec<wgpu::BindGroup>,
    under: wgpu::Texture,
    globals_buf: wgpu::Buffer,
    mirror_buf: wgpu::Buffer,
    tone_buf: wgpu::Buffer,
    inst_buf: wgpu::Buffer,
    inst_cap: usize,
    cell_bg: wgpu::BindGroup,
    p_backlight: wgpu::RenderPipeline,
    p_mul: wgpu::RenderPipeline,
    p_top: wgpu::RenderPipeline,
    filter_bgl: wgpu::BindGroupLayout,
    p_down: wgpu::RenderPipeline,
    p_bloom_down: wgpu::RenderPipeline,
    p_bloom_up: wgpu::RenderPipeline,
    down_bgs: Vec<wgpu::BindGroup>,
    mirror_bg: wgpu::BindGroup,
    p_mirror: wgpu::RenderPipeline,
    tone_bgl: wgpu::BindGroupLayout,
    p_tone: wgpu::RenderPipeline,
    clamp: wgpu::Sampler,
    screen: Screen,
    /// Zeitmessung der einzelnen Schritte (nur im Messmodus)
    pub timestamps: Option<wgpu::QuerySet>,
    // Spiegeltunnel
    tunnel_buf: wgpu::Buffer,
    card_buf: wgpu::Buffer,
    card_cap: usize,
    seam_buf: wgpu::Buffer,
    seam_cap: usize,
    tunnel_bg: wgpu::BindGroup,
    p_tbg: wgpu::RenderPipeline,
    p_card: wgpu::RenderPipeline,
    p_card_glint: wgpu::RenderPipeline,
    p_card_glow: wgpu::RenderPipeline,
    p_trail: wgpu::RenderPipeline,
    p_seam: wgpu::RenderPipeline,
}

fn hash01(i: u32) -> f32 {
    let mut x = i.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    x = ((x >> ((x >> 28) + 4)) ^ x).wrapping_mul(277_803_737);
    x = (x >> 22) ^ x;
    x as f32 / u32::MAX as f32
}

/// Kachelbares Wertrauschen
fn value_noise(x: f32, y: f32, period: usize, seed: u32) -> f32 {
    let fx = x * period as f32;
    let fy = y * period as f32;
    let (ix, iy) = (fx.floor() as i64, fy.floor() as i64);
    let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
    let s = |v: f32| v * v * (3.0 - 2.0 * v);
    let p = period as i64;
    let at = |a: i64, b: i64| hash01((a.rem_euclid(p) + b.rem_euclid(p) * p) as u32 * 2 + seed * 7919);
    let a = at(ix, iy) + (at(ix + 1, iy) - at(ix, iy)) * s(tx);
    let b = at(ix, iy + 1) + (at(ix + 1, iy + 1) - at(ix, iy + 1)) * s(tx);
    a + (b - a) * s(ty)
}

/// Struktur der Mattscheibe: R feines Korn, G größere Wolken, A Staubkörner
fn noise_data() -> Vec<u8> {
    let n = NOISE;
    let mut out = vec![0u8; n * n * 4];
    let mut dust = vec![0f32; n * n];
    for k in 0..55u32 {
        let cx = hash01(k * 3 + 1) * n as f32;
        let cy = hash01(k * 3 + 2) * n as f32;
        let r = 0.8 + hash01(k * 3 + 3) * 2.2;
        let dark = 0.35 + hash01(k * 5 + 9) * 0.65;
        for dy in -6i32..=6 {
            for dx in -6i32..=6 {
                let x = (cx as i32 + dx).rem_euclid(n as i32) as usize;
                let y = (cy as i32 + dy).rem_euclid(n as i32) as usize;
                let d2 = (dx as f32 + cx.fract()).powi(2) + (dy as f32 + cy.fract()).powi(2);
                let v = dark * (-d2 / (r * r)).exp();
                dust[y * n + x] = dust[y * n + x].max(v);
            }
        }
    }
    for y in 0..n {
        for x in 0..n {
            let (u, v) = (x as f32 / n as f32, y as f32 / n as f32);
            let fine = 0.6 * value_noise(u, v, 128, 1) + 0.4 * hash01((y * n + x) as u32 + 99);
            let cloud = 0.5 * value_noise(u, v, 6, 2) + 0.3 * value_noise(u, v, 14, 3) + 0.2 * value_noise(u, v, 32, 4);
            let i = (y * n + x) * 4;
            out[i] = (fine * 255.0) as u8;
            out[i + 1] = (cloud * 255.0) as u8;
            out[i + 2] = 128;
            out[i + 3] = (dust[y * n + x].min(1.0) * 255.0) as u8;
        }
    }
    out
}

fn f16_to_f32(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let e = ((h >> 10) & 0x1f) as i32;
    let m = (h & 0x3ff) as f32;
    match e {
        0 => sign * m * 2f32.powi(-24),
        31 => sign * 65504.0,
        _ => sign * (1.0 + m / 1024.0) * 2f32.powi(e - 15),
    }
}

fn f32_to_f16(v: f32) -> u16 {
    let x = v.to_bits();
    let sign = ((x >> 16) & 0x8000) as u16;
    let e = ((x >> 23) & 0xff) as i32 - 127 + 15;
    let m = x & 0x7f_ffff;
    if e <= 0 {
        return sign;
    }
    if e >= 31 {
        return sign | 0x7bff;
    }
    sign | ((e as u16) << 10) | ((m >> 13) as u16)
}

/// Mipmap-Stufen einer Kartenebene-Sammlung (2 × 2 gemittelt); `f16` = Halbfloat-Kanäle, sonst Bytes
fn mip_chain(data: &[u8], size: u32, layers: u32, channels: usize, f16: bool) -> Vec<Vec<u8>> {
    let bpc = if f16 { 2 } else { 1 };
    let read = |d: &[u8], i: usize| -> f32 {
        if f16 { f16_to_f32(u16::from_le_bytes([d[i * 2], d[i * 2 + 1]])) } else { d[i] as f32 }
    };
    let mut levels = vec![data.to_vec()];
    let mut s = size as usize;
    while s > 1 {
        let prev = levels.last().unwrap();
        let n = s / 2;
        let mut out = Vec::with_capacity(n * n * channels * bpc * layers as usize);
        for l in 0..layers as usize {
            for y in 0..n {
                for x in 0..n {
                    for c in 0..channels {
                        let at = |xx: usize, yy: usize| read(prev, ((l * s + yy) * s + xx) * channels + c);
                        let v = (at(2 * x, 2 * y) + at(2 * x + 1, 2 * y) + at(2 * x, 2 * y + 1) + at(2 * x + 1, 2 * y + 1)) * 0.25;
                        if f16 {
                            out.extend_from_slice(&f32_to_f16(v).to_le_bytes());
                        } else {
                            out.push(v.round().clamp(0.0, 255.0) as u8);
                        }
                    }
                }
            }
        }
        levels.push(out);
        s = n;
    }
    levels
}

fn tex_entry(binding: u32, dim: wgpu::TextureViewDimension) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: dim,
            multisampled: false,
        },
        count: None,
    }
}

fn uniform_entry(binding: u32, vis: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vis,
        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

const MULTIPLY: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Dst, dst_factor: wgpu::BlendFactor::Zero, operation: wgpu::BlendOperation::Add },
    alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
};

const ADD: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
    alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
};

#[allow(clippy::too_many_arguments)]
fn pipeline(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    vs: &str,
    fs: &str,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    buffers: &[Option<wgpu::VertexBufferLayout>],
    topology: wgpu::PrimitiveTopology,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState { module, entry_point: Some(vs), compilation_options: Default::default(), buffers },
        primitive: wgpu::PrimitiveState { topology, ..Default::default() },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fs),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn pass<'e>(enc: &'e mut wgpu::CommandEncoder, view: &wgpu::TextureView, load: wgpu::LoadOp<wgpu::Color>) -> wgpu::RenderPass<'e> {
    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

/// Durchgang mit Farbe und Geometrie der Kammer als zwei Ziele
fn pass2<'e>(enc: &'e mut wgpu::CommandEncoder, color: &wgpu::TextureView, geo: &wgpu::TextureView) -> wgpu::RenderPass<'e> {
    let att = |view| {
        Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
        })
    };
    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[att(color), att(geo)],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

fn buffer(device: &wgpu::Device, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
}

impl Renderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, out_format: wgpu::TextureFormat, width: u32, height: u32, lib: &Library) -> Renderer {
        let shader = |name: &str, src: &str| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(name), source: wgpu::ShaderSource::Wgsl(src.into()) })
        };
        let cell_sh = shader("cell", include_str!("shaders/cell.wgsl"));
        let filter_sh = shader("filter", include_str!("shaders/filter.wgsl"));
        let mirror_sh = shader("mirror", include_str!("shaders/mirror.wgsl"));
        let tone_sh = shader("tone", include_str!("shaders/tone.wgsl"));

        let repeat = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let clamp = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        // Kammer mit Mipmap-Stufen und eine Kopie für die Lichtbrechung der obersten Schicht
        let cell = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cell"),
            size: wgpu::Extent3d { width: CELL, height: CELL, depth_or_array_layers: 1 },
            mip_level_count: CELL_MIPS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let cell_mip_views: Vec<_> = (0..CELL_MIPS)
            .map(|i| cell.create_view(&wgpu::TextureViewDescriptor { base_mip_level: i, mip_level_count: Some(1), ..Default::default() }))
            .collect();
        let cell_all = cell.create_view(&Default::default());
        let geo = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("geo"),
            size: wgpu::Extent3d { width: CELL, height: CELL, depth_or_array_layers: 1 },
            mip_level_count: CELL_MIPS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let geo_mip_views: Vec<_> = (0..CELL_MIPS)
            .map(|i| geo.create_view(&wgpu::TextureViewDescriptor { base_mip_level: i, mip_level_count: Some(1), ..Default::default() }))
            .collect();
        let geo_all = geo.create_view(&Default::default());
        let under = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("under"),
            size: wgpu::Extent3d { width: CELL, height: CELL, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let under_view = under.create_view(&Default::default());

        // Struktur der Mattscheibe
        let noise = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("noise"),
            size: wgpu::Extent3d { width: NOISE as u32, height: NOISE as u32, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &noise, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &noise_data(),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(NOISE as u32 * 4), rows_per_image: Some(NOISE as u32) },
            wgpu::Extent3d { width: NOISE as u32, height: NOISE as u32, depth_or_array_layers: 1 },
        );
        let noise_view = noise.create_view(&Default::default());

        // Material-Karten der Glasteile
        let layers = lib.layers();
        let map = lib.size;
        // Mit Mipmap-Stufen: ferne Glasplättchen im Spiegeltunnel flimmern sonst
        let map_tex = |label: &str, format: wgpu::TextureFormat, bpp: u32, data: &[u8]| {
            let channels = match format {
                wgpu::TextureFormat::Rg8Unorm => 2,
                _ => 4,
            };
            let levels = mip_chain(data, map, layers, channels, bpp == 8);
            let t = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: map, height: map, depth_or_array_layers: layers },
                mip_level_count: levels.len() as u32,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            for (i, lv) in levels.iter().enumerate() {
                let s = (map >> i).max(1);
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo { texture: &t, mip_level: i as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    lv,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(s * bpp), rows_per_image: Some(s) },
                    wgpu::Extent3d { width: s, height: s, depth_or_array_layers: layers },
                );
            }
            t.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() })
        };
        let maps_a = map_tex("maps_a", wgpu::TextureFormat::Rgba16Float, 8, &lib.maps_a);
        let maps_b = map_tex("maps_b", wgpu::TextureFormat::Rgba16Float, 8, &lib.maps_b);
        let maps_c = map_tex("maps_c", wgpu::TextureFormat::Rg8Unorm, 2, &lib.maps_c);

        let globals_buf = buffer(device, std::mem::size_of::<Globals>() as u64, wgpu::BufferUsages::UNIFORM);
        let mirror_buf = buffer(device, std::mem::size_of::<MirrorU>() as u64, wgpu::BufferUsages::UNIFORM);
        let tone_buf = buffer(device, std::mem::size_of::<ToneU>() as u64, wgpu::BufferUsages::UNIFORM);
        let inst_cap = 1024;
        let inst_buf = buffer(device, (inst_cap * std::mem::size_of::<Instance>()) as u64, wgpu::BufferUsages::VERTEX);

        let cell_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cell"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                sampler_entry(1),
                tex_entry(2, wgpu::TextureViewDimension::D2),
                tex_entry(3, wgpu::TextureViewDimension::D2Array),
                tex_entry(4, wgpu::TextureViewDimension::D2Array),
                tex_entry(5, wgpu::TextureViewDimension::D2),
                tex_entry(6, wgpu::TextureViewDimension::D2Array),
            ],
        });
        let cell_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cell"),
            layout: &cell_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&repeat) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&noise_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&maps_a) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&maps_b) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&under_view) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&maps_c) },
            ],
        });
        let cell_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&cell_bgl)],
            immediate_size: 0,
        });
        let inst_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Instance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4],
        };
        let tri = wgpu::PrimitiveTopology::TriangleList;
        let strip = wgpu::PrimitiveTopology::TriangleStrip;
        // Kammer-Durchgänge schreiben Farbe und (ohne Mischen) die Geometrie der obersten Glasfläche
        let mrt = |label: &str, vs: &str, fs: &str, blend: Option<wgpu::BlendState>, buffers: &[Option<wgpu::VertexBufferLayout>], topology| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&cell_layout),
                vertex: wgpu::VertexState { module: &cell_sh, entry_point: Some(vs), compilation_options: Default::default(), buffers },
                primitive: wgpu::PrimitiveState { topology, ..Default::default() },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &cell_sh,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[
                        Some(wgpu::ColorTargetState { format: HDR, blend, write_mask: wgpu::ColorWrites::ALL }),
                        Some(wgpu::ColorTargetState { format: HDR, blend: None, write_mask: wgpu::ColorWrites::ALL }),
                    ],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let p_backlight = mrt("backlight", "vs_full", "fs_backlight", None, &[], tri);
        let p_mul = mrt("mul", "vs_piece", "fs_mul", Some(MULTIPLY), &[Some(inst_layout.clone())], strip);
        let p_top = mrt("top", "vs_piece", "fs_top", Some(ADD), &[Some(inst_layout)], strip);

        let filter_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("filter"),
            entries: &[tex_entry(0, wgpu::TextureViewDimension::D2), sampler_entry(1)],
        });
        let filter_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&filter_bgl)],
            immediate_size: 0,
        });
        let p_down = pipeline(device, "down", &filter_layout, &filter_sh, "vs_full", "fs_down", HDR, None, &[], tri);
        let p_bloom_down = pipeline(device, "bloom_down", &filter_layout, &filter_sh, "vs_full", "fs_bloom_down", HDR, None, &[], tri);
        let p_bloom_up = pipeline(device, "bloom_up", &filter_layout, &filter_sh, "vs_full", "fs_bloom_up", HDR, Some(ADD), &[], tri);
        let filter_bg = |view: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &filter_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&clamp) },
                ],
            })
        };
        let down_bgs = (0..CELL_MIPS - 1).map(|i| filter_bg(&cell_mip_views[i as usize])).collect();
        let geo_down_bgs = (0..CELL_MIPS - 1).map(|i| filter_bg(&geo_mip_views[i as usize])).collect();

        let mirror_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mirror"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::FRAGMENT),
                sampler_entry(1),
                tex_entry(2, wgpu::TextureViewDimension::D2),
                tex_entry(3, wgpu::TextureViewDimension::D2),
            ],
        });
        let mirror_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mirror"),
            layout: &mirror_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: mirror_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&clamp) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&cell_all) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&geo_all) },
            ],
        });
        let mirror_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&mirror_bgl)],
            immediate_size: 0,
        });
        let p_mirror = pipeline(device, "mirror", &mirror_layout, &mirror_sh, "vs_full", "fs_mirror", HDR, None, &[], tri);

        let tone_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tone"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::FRAGMENT),
                sampler_entry(1),
                tex_entry(2, wgpu::TextureViewDimension::D2),
                tex_entry(3, wgpu::TextureViewDimension::D2),
            ],
        });
        let tone_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&tone_bgl)],
            immediate_size: 0,
        });
        let p_tone = pipeline(device, "tone", &tone_layout, &tone_sh, "vs_full", "fs_tone", out_format, None, &[], tri);

        // Spiegeltunnel: Hintergrund, Glasplättchen (multiplikativ), Kanten und Glanz (additiv)
        let tunnel_sh = shader("tunnel", include_str!("shaders/tunnel.wgsl"));
        let tunnel_buf = buffer(device, std::mem::size_of::<TunnelU>() as u64, wgpu::BufferUsages::UNIFORM);
        let card_cap = 8192;
        let card_buf = buffer(device, (card_cap * std::mem::size_of::<Card>()) as u64, wgpu::BufferUsages::VERTEX);
        let seam_cap = 1024;
        let seam_buf = buffer(device, (seam_cap * std::mem::size_of::<Seam>()) as u64, wgpu::BufferUsages::VERTEX);
        let tunnel_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tunnel"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                sampler_entry(1),
                tex_entry(2, wgpu::TextureViewDimension::D2Array),
                tex_entry(3, wgpu::TextureViewDimension::D2Array),
                tex_entry(4, wgpu::TextureViewDimension::D2Array),
            ],
        });
        let tunnel_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tunnel"),
            layout: &tunnel_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: tunnel_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&clamp) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&maps_a) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&maps_b) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&maps_c) },
            ],
        });
        let tunnel_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&tunnel_bgl)],
            immediate_size: 0,
        });
        let card_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Card>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4],
        };
        let seam_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Seam>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x4],
        };
        let p_tbg = pipeline(device, "tunnel_bg", &tunnel_layout, &tunnel_sh, "vs_full", "fs_bg", HDR, None, &[], tri);
        let p_card = pipeline(device, "card", &tunnel_layout, &tunnel_sh, "vs_card", "fs_card", HDR, Some(MULTIPLY), &[Some(card_layout.clone())], strip);
        let p_card_glint = pipeline(device, "card_glint", &tunnel_layout, &tunnel_sh, "vs_card", "fs_card_glint", HDR, Some(ADD), &[Some(card_layout.clone())], strip);
        let p_card_glow = pipeline(device, "card_glow", &tunnel_layout, &tunnel_sh, "vs_card", "fs_card_glow", HDR, Some(ADD), &[Some(card_layout.clone())], strip);
        let p_trail = pipeline(device, "trail", &tunnel_layout, &tunnel_sh, "vs_trail", "fs_trail", HDR, Some(ADD), &[Some(card_layout)], strip);
        let p_seam = pipeline(device, "seam", &tunnel_layout, &tunnel_sh, "vs_seam", "fs_seam", HDR, Some(ADD), &[Some(seam_layout)], strip);

        let screen = Self::make_screen(device, &filter_bgl, &tone_bgl, &tone_buf, &clamp, width, height);
        Renderer {
            device: device.clone(),
            queue: queue.clone(),
            cell,
            cell_mip_views,
            geo_mip_views,
            geo_down_bgs,
            under,
            globals_buf,
            mirror_buf,
            tone_buf,
            inst_buf,
            inst_cap,
            cell_bg,
            p_backlight,
            p_mul,
            p_top,
            filter_bgl,
            p_down,
            p_bloom_down,
            p_bloom_up,
            down_bgs,
            mirror_bg,
            p_mirror,
            tone_bgl,
            p_tone,
            clamp,
            screen,
            timestamps: None,
            tunnel_buf,
            card_buf,
            card_cap,
            seam_buf,
            seam_cap,
            tunnel_bg,
            p_tbg,
            p_card,
            p_card_glint,
            p_card_glow,
            p_trail,
            p_seam,
        }
    }

    fn make_screen(
        device: &wgpu::Device,
        filter_bgl: &wgpu::BindGroupLayout,
        tone_bgl: &wgpu::BindGroupLayout,
        tone_buf: &wgpu::Buffer,
        clamp: &wgpu::Sampler,
        width: u32,
        height: u32,
    ) -> Screen {
        let width = width.max(8);
        let height = height.max(8);
        let tex = |w: u32, h: u32, mips: u32| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: mips,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        let scene = tex(width, height, 1);
        let scene_view = scene.create_view(&Default::default());
        let bw = (width / 2).max(1);
        let bh = (height / 2).max(1);
        let mips = BLOOM_MIPS.min(32 - bw.min(bh).leading_zeros()).max(1);
        let bloom = tex(bw, bh, mips);
        let bloom_views: Vec<_> = (0..mips)
            .map(|i| bloom.create_view(&wgpu::TextureViewDescriptor { base_mip_level: i, mip_level_count: Some(1), ..Default::default() }))
            .collect();
        let fbg = |view: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: filter_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(clamp) },
                ],
            })
        };
        let mut bloom_down_bgs = vec![fbg(&scene_view)];
        for i in 0..mips as usize - 1 {
            bloom_down_bgs.push(fbg(&bloom_views[i]));
        }
        let bloom_up_bgs = (1..mips as usize).map(|i| fbg(&bloom_views[i])).collect();
        let tone_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: tone_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: tone_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(clamp) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&scene_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&bloom_views[0]) },
            ],
        });
        Screen { width, height, scene_view, bloom_views, bloom_down_bgs, bloom_up_bgs, tone_bg }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width.max(8) == self.screen.width && height.max(8) == self.screen.height {
            return;
        }
        self.screen = Self::make_screen(&self.device, &self.filter_bgl, &self.tone_bgl, &self.tone_buf, &self.clamp, width, height);
    }

    pub fn render(&mut self, enc: &mut wgpu::CommandEncoder, out: &wgpu::TextureView, f: &Frame) {
        // Nur den Bereich der Kammer berechnen, den die Spiegel tatsächlich zeigen
        let r = f.view_rect;
        let scissor = |level: u32| {
            let size = (CELL >> level).max(1) as f32;
            let x0 = (((r[0] * 0.5 + 0.5) * size).floor() as i64).clamp(0, size as i64) as u32;
            let x1 = (((r[2] * 0.5 + 0.5) * size).ceil() as i64).clamp(0, size as i64) as u32;
            let y0 = (((0.5 - r[3] * 0.5) * size).floor() as i64).clamp(0, size as i64) as u32;
            let y1 = (((0.5 - r[1] * 0.5) * size).ceil() as i64).clamp(0, size as i64) as u32;
            (x0, y0, (x1 - x0).max(1), (y1 - y0).max(1))
        };
        let (sx, sy, sw, sh) = scissor(0);
        let ts = self.timestamps.clone();
        let stamp = |enc: &mut wgpu::CommandEncoder, i: u32| {
            if let Some(q) = &ts {
                enc.write_timestamp(q, i);
            }
        };
        stamp(enc, 0);
        let n_lower = f.lower.len();
        let n_all = n_lower + f.top.len();
        let n_total = n_all + f.glint.len();
        if n_total > self.inst_cap {
            self.inst_cap = n_total.next_power_of_two();
            self.inst_buf = buffer(&self.device, (self.inst_cap * std::mem::size_of::<Instance>()) as u64, wgpu::BufferUsages::VERTEX);
        }
        if n_total > 0 {
            let mut all = Vec::with_capacity(n_total);
            all.extend_from_slice(f.lower);
            all.extend_from_slice(f.top);
            all.extend_from_slice(f.glint);
            self.queue.write_buffer(&self.inst_buf, 0, bytemuck::cast_slice(&all));
        }
        self.queue.write_buffer(&self.globals_buf, 0, bytemuck::bytes_of(&f.globals));
        self.queue.write_buffer(&self.mirror_buf, 0, bytemuck::bytes_of(&f.mirror));
        self.queue.write_buffer(&self.tone_buf, 0, bytemuck::bytes_of(&f.tone));
        let (lo, all, total) = (n_lower as u32, n_all as u32, n_total as u32);

        {
            let mut p = pass2(enc, &self.cell_mip_views[0], &self.geo_mip_views[0]);
            p.set_scissor_rect(sx, sy, sw, sh);
            p.set_bind_group(0, &self.cell_bg, &[]);
            p.set_pipeline(&self.p_backlight);
            p.draw(0..3, 0..1);
            if lo > 0 {
                p.set_vertex_buffer(0, self.inst_buf.slice(..));
                p.set_pipeline(&self.p_mul);
                p.draw(0..4, 0..lo);
            }
        }
        stamp(enc, 1);
        if all > lo {
            let origin = wgpu::Origin3d { x: sx, y: sy, z: 0 };
            enc.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo { texture: &self.cell, mip_level: 0, origin, aspect: wgpu::TextureAspect::All },
                wgpu::TexelCopyTextureInfo { texture: &self.under, mip_level: 0, origin, aspect: wgpu::TextureAspect::All },
                wgpu::Extent3d { width: sw, height: sh, depth_or_array_layers: 1 },
            );
        }
        stamp(enc, 2);
        // Glanzlichter entstehen jetzt im Spiegel-Shader aus dem echten Blickwinkel
        let _ = total;
        if all > lo {
            let mut p = pass2(enc, &self.cell_mip_views[0], &self.geo_mip_views[0]);
            p.set_scissor_rect(sx, sy, sw, sh);
            p.set_bind_group(0, &self.cell_bg, &[]);
            p.set_vertex_buffer(0, self.inst_buf.slice(..));
            p.set_pipeline(&self.p_top);
            p.draw(0..4, lo..all);
        }
        stamp(enc, 3);
        for i in 1..CELL_MIPS as usize {
            let mut p = pass(enc, &self.cell_mip_views[i], wgpu::LoadOp::Load);
            let (x, y, w, h) = scissor(i as u32);
            p.set_scissor_rect(x, y, w, h);
            p.set_pipeline(&self.p_down);
            p.set_bind_group(0, &self.down_bgs[i - 1], &[]);
            p.draw(0..3, 0..1);
            drop(p);
            let mut p = pass(enc, &self.geo_mip_views[i], wgpu::LoadOp::Load);
            p.set_scissor_rect(x, y, w, h);
            p.set_pipeline(&self.p_down);
            p.set_bind_group(0, &self.geo_down_bgs[i - 1], &[]);
            p.draw(0..3, 0..1);
        }
        stamp(enc, 4);
        {
            let mut p = pass(enc, &self.screen.scene_view, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
            p.set_pipeline(&self.p_mirror);
            p.set_bind_group(0, &self.mirror_bg, &[]);
            p.draw(0..3, 0..1);
        }
        stamp(enc, 5);
        self.post(enc, out);
        stamp(enc, 6);
        stamp(enc, 7);
    }

    /// Spiegeltunnel zeichnen: Ferne, Glasplättchen, Kanten, Glanz; danach Glühen und Farbumwandlung
    pub fn render_tunnel(&mut self, enc: &mut wgpu::CommandEncoder, out: &wgpu::TextureView, tu: &TunnelU, cards: &[Card], seams: &[Seam], tone: &crate::render::ToneU) {
        if cards.len() > self.card_cap {
            self.card_cap = cards.len().next_power_of_two();
            self.card_buf = buffer(&self.device, (self.card_cap * std::mem::size_of::<Card>()) as u64, wgpu::BufferUsages::VERTEX);
        }
        if seams.len() > self.seam_cap {
            self.seam_cap = seams.len().next_power_of_two();
            self.seam_buf = buffer(&self.device, (self.seam_cap * std::mem::size_of::<Seam>()) as u64, wgpu::BufferUsages::VERTEX);
        }
        if !cards.is_empty() {
            self.queue.write_buffer(&self.card_buf, 0, bytemuck::cast_slice(cards));
        }
        if !seams.is_empty() {
            self.queue.write_buffer(&self.seam_buf, 0, bytemuck::cast_slice(seams));
        }
        if let Some(q) = &self.timestamps {
            enc.write_timestamp(q, 0);
        }
        self.queue.write_buffer(&self.tunnel_buf, 0, bytemuck::bytes_of(tu));
        self.queue.write_buffer(&self.tone_buf, 0, bytemuck::bytes_of(tone));
        {
            let mut p = pass(enc, &self.screen.scene_view, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
            p.set_bind_group(0, &self.tunnel_bg, &[]);
            p.set_pipeline(&self.p_tbg);
            p.draw(0..3, 0..1);
            if !cards.is_empty() {
                p.set_vertex_buffer(0, self.card_buf.slice(..));
                // Hell: Glas filtert das Licht; dunkel: die Steine leuchten selbst
                p.set_pipeline(if tu.mode[0] > 0.5 { &self.p_card_glow } else { &self.p_card });
                p.draw(0..4, 0..cards.len() as u32);
            }
            // Lichtspuren nur im dunklen Raum und nur, wenn sie gerade sichtbar sind
            let drive = tu.trail[2] + tu.music[3] + 0.4 * tu.music[0];
            if !cards.is_empty() && tu.mode[0] > 0.5 && tu.trail[1] > 0.0 && drive > 0.02 {
                p.set_vertex_buffer(0, self.card_buf.slice(..));
                p.set_pipeline(&self.p_trail);
                p.draw(0..4, 0..cards.len() as u32);
            }
            if !seams.is_empty() {
                p.set_vertex_buffer(0, self.seam_buf.slice(..));
                p.set_pipeline(&self.p_seam);
                p.draw(0..4, 0..seams.len() as u32);
            }
            if !cards.is_empty() {
                p.set_vertex_buffer(0, self.card_buf.slice(..));
                p.set_pipeline(&self.p_card_glint);
                p.draw(0..4, 0..cards.len() as u32);
            }
        }
        self.post(enc, out);
        if let Some(q) = &self.timestamps {
            for i in 1..8 {
                enc.write_timestamp(q, i);
            }
        }
    }

    /// Glühen und Farbumwandlung, gemeinsam für beide Ansichten
    fn post(&mut self, enc: &mut wgpu::CommandEncoder, out: &wgpu::TextureView) {
        let mips = self.screen.bloom_views.len();
        for i in 0..mips {
            let mut p = pass(enc, &self.screen.bloom_views[i], wgpu::LoadOp::Clear(wgpu::Color::BLACK));
            p.set_pipeline(&self.p_bloom_down);
            p.set_bind_group(0, &self.screen.bloom_down_bgs[i], &[]);
            p.draw(0..3, 0..1);
        }
        for i in (0..mips - 1).rev() {
            let mut p = pass(enc, &self.screen.bloom_views[i], wgpu::LoadOp::Load);
            p.set_pipeline(&self.p_bloom_up);
            p.set_bind_group(0, &self.screen.bloom_up_bgs[i], &[]);
            p.draw(0..3, 0..1);
        }
        {
            let mut p = pass(enc, out, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
            p.set_pipeline(&self.p_tone);
            p.set_bind_group(0, &self.screen.tone_bg, &[]);
            p.draw(0..3, 0..1);
        }
    }
}
