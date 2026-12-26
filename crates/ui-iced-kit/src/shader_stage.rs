//! Custom `wgpu` WGSL image resampling stage (`L5`) for `SharpBilinear`, `Bicubic`, and `Lanczos3`.
//!
//! Used by `ImageStage` when the user selects a high-quality GPU filter not covered by
//! `iced::advanced::image::FilterMethod` (`Linear` / `Nearest`). Zero `unsafe`, zero extra deps.

use std::collections::HashMap;

use iced::advanced::image::Handle;
use iced::widget::shader::{self, Program};
use iced::{Element, Length, Rectangle, mouse, wgpu};
use photon_image_viewer_engine_ui::PreviewFilter;

use crate::image_stage::TileQuad;

const MAX_CACHED_SHADER_TEXTURES: usize = 64;
const UNIFORM_BYTE_LEN: usize = 112; // 28 x f32 (std140-safe 16-byte aligned)

const WGSL_SOURCE: &str = r#"
struct Uniforms {
    bounds_size: vec2<f32>,
    quad_center: vec2<f32>,
    quad_size: vec2<f32>,
    tex_size: vec2<f32>,
    rot_sin_cos: vec2<f32>,
    mode_and_srgb: vec2<f32>,
    color_light: vec4<f32>,
    color_tone: vec4<f32>,
    color_hsv: vec4<f32>,
    color_flags: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var src_samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let uv = corners[idx];
    let local = (uv - vec2<f32>(0.5, 0.5)) * u.quad_size;
    let s = u.rot_sin_cos.x;
    let c = u.rot_sin_cos.y;
    let rot = vec2<f32>(local.x * c - local.y * s, local.x * s + local.y * c);
    let px = u.quad_center + rot;
    let ndc = vec2<f32>(
        (px.x / max(u.bounds_size.x, 1.0)) * 2.0 - 1.0,
        1.0 - (px.y / max(u.bounds_size.y, 1.0)) * 2.0,
    );
    var out: VsOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = uv;
    return out;
}

fn load_clamped(coord: vec2<i32>) -> vec4<f32> {
    let dim = vec2<i32>(textureDimensions(src_tex));
    let max_c = max(dim - vec2<i32>(1, 1), vec2<i32>(0, 0));
    let cc = clamp(coord, vec2<i32>(0, 0), max_c);
    return textureLoad(src_tex, cc, 0);
}

fn catmull_rom(x: f32) -> f32 {
    let ax = abs(x);
    if ax < 1.0 {
        return 1.5 * ax * ax * ax - 2.5 * ax * ax + 1.0;
    }
    if ax < 2.0 {
        return -0.5 * ax * ax * ax + 2.5 * ax * ax - 4.0 * ax + 2.0;
    }
    return 0.0;
}

fn sinc(x: f32) -> f32 {
    let ax = abs(x);
    if ax < 1e-5 {
        return 1.0;
    }
    let px = 3.14159265359 * x;
    return sin(px) / px;
}

fn lanczos3(x: f32) -> f32 {
    if abs(x) >= 3.0 {
        return 0.0;
    }
    return sinc(x) * sinc(x / 3.0);
}

fn sample_sharp_bilinear(uv: vec2<f32>) -> vec4<f32> {
    let texel = uv * u.tex_size;
    let scale = max(vec2<f32>(1.0, 1.0), u.quad_size / max(u.tex_size, vec2<f32>(1.0, 1.0)));
    let base = floor(texel) + vec2<f32>(0.5, 0.5);
    let frac = texel - floor(texel) - vec2<f32>(0.5, 0.5);
    let s = clamp(frac * scale, vec2<f32>(-0.5, -0.5), vec2<f32>(0.5, 0.5));
    let sharp_uv = (base + s) / max(u.tex_size, vec2<f32>(1.0, 1.0));
    return textureSampleLevel(src_tex, src_samp, sharp_uv, 0.0);
}

fn sample_bicubic(uv: vec2<f32>) -> vec4<f32> {
    let pos = uv * u.tex_size - vec2<f32>(0.5, 0.5);
    let base = floor(pos);
    let f = pos - base;
    let ib = vec2<i32>(base);
    var acc = vec4<f32>(0.0);
    var wsum = 0.0;
    for (var j = -1; j <= 2; j = j + 1) {
        let wy = catmull_rom(f.y - f32(j));
        for (var i = -1; i <= 2; i = i + 1) {
            let wx = catmull_rom(f.x - f32(i));
            let w = wx * wy;
            acc = acc + load_clamped(ib + vec2<i32>(i, j)) * w;
            wsum = wsum + w;
        }
    }
    let out = acc / max(wsum, 1e-5);
    return clamp(out, vec4<f32>(0.0), vec4<f32>(1.0));
}

fn sample_lanczos3(uv: vec2<f32>) -> vec4<f32> {
    let pos = uv * u.tex_size - vec2<f32>(0.5, 0.5);
    let base = floor(pos);
    let f = pos - base;
    let ib = vec2<i32>(base);
    var acc = vec4<f32>(0.0);
    var wsum = 0.0;
    for (var j = -2; j <= 3; j = j + 1) {
        let wy = lanczos3(f.y - f32(j));
        for (var i = -2; i <= 3; i = i + 1) {
            let wx = lanczos3(f.x - f32(i));
            let w = wx * wy;
            acc = acc + load_clamped(ib + vec2<i32>(i, j)) * w;
            wsum = wsum + w;
        }
    }
    let out = acc / max(wsum, 1e-5);
    return clamp(out, vec4<f32>(0.0), vec4<f32>(1.0));
}

fn linear_to_srgb_ch(x: f32) -> f32 {
    let c = clamp(x, 0.0, 1.0);
    if c <= 0.0031308 {
        return c * 12.92;
    }
    return 1.055 * pow(c, 1.0 / 2.4) - 0.055;
}

fn srgb_to_linear_ch(x: f32) -> f32 {
    let c = clamp(x, 0.0, 1.0);
    if c <= 0.04045 {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn rgb_to_hsv(rgb: vec3<f32>) -> vec3<f32> {
    let max_c = max(max(rgb.r, rgb.g), rgb.b);
    let min_c = min(min(rgb.r, rgb.g), rgb.b);
    let delta = max_c - min_c;
    var h = 0.0;
    if delta > 1e-6 {
        if abs(max_c - rgb.r) <= 1e-6 {
            h = (((rgb.g - rgb.b) / delta) % 6.0 + 6.0) % 6.0 / 6.0;
        } else if abs(max_c - rgb.g) <= 1e-6 {
            h = (((rgb.b - rgb.r) / delta) + 2.0) / 6.0;
        } else {
            h = (((rgb.r - rgb.g) / delta) + 4.0) / 6.0;
        }
    }
    var s = 0.0;
    if max_c > 1e-6 {
        s = delta / max_c;
    }
    return vec3<f32>(h, s, max_c);
}

fn hsv_to_rgb(hsv: vec3<f32>) -> vec3<f32> {
    let h = fract(hsv.x);
    let s = hsv.y;
    let v = hsv.z;
    let h6 = h * 6.0;
    let c = v * s;
    let x = c * (1.0 - abs((h6 % 2.0) - 1.0));
    let m = v - c;
    var rgb = vec3<f32>(0.0);
    if h6 < 1.0 {
        rgb = vec3<f32>(c, x, 0.0);
    } else if h6 < 2.0 {
        rgb = vec3<f32>(x, c, 0.0);
    } else if h6 < 3.0 {
        rgb = vec3<f32>(0.0, c, x);
    } else if h6 < 4.0 {
        rgb = vec3<f32>(0.0, x, c);
    } else if h6 < 5.0 {
        rgb = vec3<f32>(x, 0.0, c);
    } else {
        rgb = vec3<f32>(c, 0.0, x);
    }
    return rgb + vec3<f32>(m);
}

fn apply_color_adjust(c: vec4<f32>) -> vec4<f32> {
    if u.color_flags.x < 0.5 {
        return c;
    }
    let is_srgb = u.mode_and_srgb.y > 0.5;
    var rgb = c.rgb;
    if is_srgb {
        rgb = vec3<f32>(linear_to_srgb_ch(rgb.r), linear_to_srgb_ch(rgb.g), linear_to_srgb_ch(rgb.b));
    }

    // 1. White balance
    let temp = u.color_tone.z;
    let tint = u.color_tone.w;
    rgb = rgb + vec3<f32>(temp + tint * 0.5, -tint, -temp + tint * 0.5);

    // 2. Exposure
    rgb = rgb * u.color_light.x;

    // 3. Brightness & 4. Contrast
    let mid = vec3<f32>(128.0 / 255.0);
    rgb = (rgb + vec3<f32>(u.color_light.y) - mid) * u.color_light.z + mid;

    // 5. Shadows & Highlights
    let hi = u.color_tone.x;
    let sh = u.color_tone.y;
    if abs(hi) > 1e-5 || abs(sh) > 1e-5 {
        let clamped = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        let luma_t = clamp(dot(clamped, vec3<f32>(0.299, 0.587, 0.114)), 0.0, 1.0);
        let sh_w = (1.0 - luma_t) * (1.0 - luma_t);
        let hi_w = luma_t * luma_t;
        rgb = rgb + vec3<f32>(sh * sh_w + hi * hi_w);
    }

    // 6. Gamma
    let inv_gamma = u.color_light.w;
    if abs(inv_gamma - 1.0) > 1e-4 {
        rgb = pow(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(inv_gamma));
    }

    // 7. HSV (Hue / Value / Vibrance)
    let hue_shift = u.color_hsv.x;
    let val_mul = u.color_hsv.z;
    let vibrance = u.color_hsv.w;
    if abs(hue_shift) > 1e-5 || abs(val_mul - 1.0) > 1e-4 || abs(vibrance) > 1e-5 {
        var hsv = rgb_to_hsv(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)));
        hsv.x = fract(hsv.x + hue_shift);
        hsv.z = clamp(hsv.z * val_mul, 0.0, 1.0);
        hsv.y = clamp(hsv.y * (1.0 + vibrance * (1.0 - hsv.y)), 0.0, 1.0);
        rgb = hsv_to_rgb(hsv);
    }

    // 8. Saturation
    let luma = dot(rgb, vec3<f32>(0.299, 0.587, 0.114));
    rgb = vec3<f32>(luma) + (rgb - vec3<f32>(luma)) * u.color_hsv.y;
    rgb = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));

    if is_srgb {
        rgb = vec3<f32>(srgb_to_linear_ch(rgb.r), srgb_to_linear_ch(rgb.g), srgb_to_linear_ch(rgb.b));
    }
    return vec4<f32>(rgb, c.a);
}

fn sample_nearest(uv: vec2<f32>) -> vec4<f32> {
    let coord = vec2<i32>(floor(uv * u.tex_size));
    return load_clamped(coord);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let mode = u.mode_and_srgb.x;
    var color: vec4<f32>;
    if mode < 0.5 {
        color = sample_sharp_bilinear(in.uv);
    } else if mode < 1.5 {
        color = sample_bicubic(in.uv);
    } else if mode < 2.5 {
        color = sample_lanczos3(in.uv);
    } else if mode < 3.5 {
        color = textureSampleLevel(src_tex, src_samp, in.uv, 0.0);
    } else {
        color = sample_nearest(in.uv);
    }
    return apply_color_adjust(color);
}
"#;

/// Returns `true` if `filter` requires the custom `wgpu` WGSL resampling shader.
pub const fn uses_shader_filter(filter: PreviewFilter) -> bool {
    matches!(filter, PreviewFilter::SharpBilinear | PreviewFilter::Bicubic | PreviewFilter::Lanczos3)
}

/// Returns `true` if either `filter` or an active `color_adjust` preview requires the GPU shader stage.
pub const fn uses_shader_stage(filter: PreviewFilter, color_adjust: Option<[f32; 12]>) -> bool {
    uses_shader_filter(filter) || color_adjust.is_some()
}

fn shader_mode_id(filter: PreviewFilter, zoom: f32) -> f32 {
    match filter {
        PreviewFilter::SharpBilinear => 0.0,
        PreviewFilter::Bicubic => 1.0,
        PreviewFilter::Lanczos3 => 2.0,
        PreviewFilter::Bilinear => 3.0,
        PreviewFilter::Nearest => 4.0,
        PreviewFilter::Auto => {
            if filter.use_linear(zoom) {
                3.0
            } else {
                4.0
            }
        }
    }
}

/// Packed WGSL color-adjustment uniforms (`light`, `tone`, `hsv`, `flags`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PackedColorAdjust {
    pub light: [f32; 4],
    pub tone: [f32; 4],
    pub hsv: [f32; 4],
    pub flags: [f32; 4],
}

/// Packs optional `[exposure, brightness, contrast, gamma, highlights, shadows, temperature, tint,
/// hue, saturation, value, vibrance]` into WGSL uniform coefficients.
pub fn pack_color_adjust_uniform(color_adjust: Option<[f32; 12]>) -> PackedColorAdjust {
    match color_adjust {
        Some(p) => {
            let exp_mul = 2.0_f32.powf(p[0].clamp(-100.0, 100.0) / 50.0);
            let brightness = p[1].clamp(-100.0, 100.0) / 100.0;
            let contrast = (p[2].clamp(-100.0, 100.0) + 100.0) / 100.0;
            let inv_gamma = 2.0_f32.powf(-p[3].clamp(-100.0, 100.0) / 100.0);
            let highlights = p[4].clamp(-100.0, 100.0) / 100.0 * 0.35;
            let shadows = p[5].clamp(-100.0, 100.0) / 100.0 * 0.35;
            let temp = p[6].clamp(-100.0, 100.0) / 100.0 * 0.25;
            let tint = p[7].clamp(-100.0, 100.0) / 100.0 * 0.20;
            let hue = p[8].clamp(-180.0, 180.0) / 360.0;
            let sat = (p[9].clamp(-100.0, 100.0) + 100.0) / 100.0;
            let val = (p[10].clamp(-100.0, 100.0) + 100.0) / 100.0;
            let vib = p[11].clamp(-100.0, 100.0) / 100.0;
            PackedColorAdjust {
                light: [exp_mul, brightness, contrast, inv_gamma],
                tone: [highlights, shadows, temp, tint],
                hsv: [hue, sat, val, vib],
                flags: [1.0, 0.0, 0.0, 0.0],
            }
        }
        None => PackedColorAdjust {
            light: [1.0, 0.0, 1.0, 1.0],
            tone: [0.0, 0.0, 0.0, 0.0],
            hsv: [0.0, 1.0, 1.0, 0.0],
            flags: [0.0, 0.0, 0.0, 0.0],
        },
    }
}

/// GPU-accelerated resampling & color-adjustment stage rendering an overview image plus optional LOD tiles via WGSL.
#[derive(Clone)]
pub struct ShaderImageStage {
    pub overview: Handle,
    pub draw_w: f32,
    pub draw_h: f32,
    pub pan: [f32; 2],
    pub rad: f32,
    pub zoom: f32,
    pub tiles: Vec<TileQuad>,
    pub preview_filter: PreviewFilter,
    pub color_adjust: Option<[f32; 12]>,
}

impl ShaderImageStage {
    pub fn into_element<'a, Message: 'a>(self) -> Element<'a, Message> {
        shader::Shader::new(self).width(Length::Fill).height(Length::Fill).into()
    }
}

#[derive(Clone, Debug)]
struct DrawItem {
    handle: Handle,
    center: [f32; 2],
    size: [f32; 2],
    rad: f32,
}

impl DrawItem {
    fn rgba_parts(&self) -> Option<(iced::advanced::image::Id, u32, u32, &[u8])> {
        match &self.handle {
            Handle::Rgba { id, width, height, pixels } => Some((*id, *width, *height, pixels.as_ref())),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub struct FilterStagePrimitive {
    items: Vec<DrawItem>,
    mode: f32,
    color_adjust: PackedColorAdjust,
}

impl<Message> Program<Message> for ShaderImageStage {
    type State = ();
    type Primitive = FilterStagePrimitive;

    fn draw(&self, _state: &Self::State, _cursor: mouse::Cursor, bounds: Rectangle) -> Self::Primitive {
        let mut items = Vec::with_capacity(1 + self.tiles.len());
        let ov_center = [bounds.width * 0.5 + self.pan[0], bounds.height * 0.5 + self.pan[1]];
        if matches!(&self.overview, Handle::Rgba { .. }) {
            items.push(DrawItem {
                handle: self.overview.clone(),
                center: ov_center,
                size: [self.draw_w, self.draw_h],
                rad: self.rad,
            });
        }
        for tile in &self.tiles {
            if matches!(&tile.handle, Handle::Rgba { .. }) {
                items.push(DrawItem {
                    handle: tile.handle.clone(),
                    center: [tile.rel_x + tile.width * 0.5, tile.rel_y + tile.height * 0.5],
                    size: [tile.width, tile.height],
                    rad: self.rad,
                });
            }
        }
        FilterStagePrimitive {
            items,
            mode: shader_mode_id(self.preview_filter, self.zoom),
            color_adjust: pack_color_adjust_uniform(self.color_adjust),
        }
    }
}

struct CachedTexture {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
    last_used: u64,
}

struct PreparedDraw {
    bind_group: wgpu::BindGroup,
}

pub struct FilterStagePipeline {
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    tex_format: wgpu::TextureFormat,
    textures: HashMap<iced::advanced::image::Id, CachedTexture>,
    uniform_buffers: Vec<wgpu::Buffer>,
    prepared: Vec<PreparedDraw>,
    frame: u64,
}

impl FilterStagePipeline {
    fn ensure_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        item: &DrawItem,
    ) -> Option<wgpu::TextureView> {
        let (id, width, height, pixels) = item.rgba_parts()?;
        let expected_len = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if width == 0 || height == 0 || pixels.len() < expected_len {
            return None;
        }
        let needs_upload = self.textures.get(&id).is_none_or(|t| t.width != width || t.height != height);
        if needs_upload {
            self.evict_if_full();
            let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("koga_shader_stage_tex"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.tex_format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &pixels[..expected_len],
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: Some(height) },
                size,
            );
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.textures.insert(id, CachedTexture { _texture: texture, view, width, height, last_used: self.frame });
        } else if let Some(entry) = self.textures.get_mut(&id) {
            entry.last_used = self.frame;
        }
        self.textures.get(&id).map(|t| t.view.clone())
    }

    fn evict_if_full(&mut self) {
        while self.textures.len() >= MAX_CACHED_SHADER_TEXTURES {
            let oldest = self.textures.iter().min_by_key(|(_, v)| v.last_used).map(|(k, _)| *k);
            let Some(id) = oldest else {
                break;
            };
            self.textures.remove(&id);
        }
    }

    fn ensure_uniform_buffer(&mut self, device: &wgpu::Device, idx: usize) {
        while self.uniform_buffers.len() <= idx {
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("koga_shader_stage_uniform"),
                size: UNIFORM_BYTE_LEN as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.uniform_buffers.push(buf);
        }
    }
}

fn pack_uniforms(
    bounds: &Rectangle,
    item: &DrawItem,
    mode: f32,
    is_srgb: bool,
    color_adjust: PackedColorAdjust,
) -> [u8; UNIFORM_BYTE_LEN] {
    let (sin, cos) = item.rad.sin_cos();
    let (w, h) = item.rgba_parts().map_or((1, 1), |(_, w, h, _)| (w, h));
    let floats: [f32; 28] = [
        bounds.width,
        bounds.height,
        item.center[0],
        item.center[1],
        item.size[0],
        item.size[1],
        w.max(1) as f32,
        h.max(1) as f32,
        sin,
        cos,
        mode,
        if is_srgb { 1.0 } else { 0.0 },
        color_adjust.light[0],
        color_adjust.light[1],
        color_adjust.light[2],
        color_adjust.light[3],
        color_adjust.tone[0],
        color_adjust.tone[1],
        color_adjust.tone[2],
        color_adjust.tone[3],
        color_adjust.hsv[0],
        color_adjust.hsv[1],
        color_adjust.hsv[2],
        color_adjust.hsv[3],
        color_adjust.flags[0],
        color_adjust.flags[1],
        color_adjust.flags[2],
        color_adjust.flags[3],
    ];
    let mut out = [0u8; UNIFORM_BYTE_LEN];
    for (i, &v) in floats.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    out
}

impl shader::Pipeline for FilterStagePipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("koga_shader_stage_wgsl"),
            source: wgpu::ShaderSource::Wgsl(WGSL_SOURCE.into()),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("koga_shader_stage_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("koga_shader_stage_layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("koga_shader_stage_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader_mod,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader_mod,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("koga_shader_stage_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..wgpu::SamplerDescriptor::default()
        });
        let tex_format =
            if format.is_srgb() { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm };
        Self {
            pipeline,
            bind_group_layout,
            sampler,
            tex_format,
            textures: HashMap::new(),
            uniform_buffers: Vec::new(),
            prepared: Vec::new(),
            frame: 0,
        }
    }
}

impl shader::Primitive for FilterStagePrimitive {
    type Pipeline = FilterStagePipeline;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        _viewport: &shader::Viewport,
    ) {
        pipeline.frame = pipeline.frame.wrapping_add(1);
        pipeline.prepared.clear();
        for (idx, item) in self.items.iter().enumerate() {
            pipeline.ensure_uniform_buffer(device, idx);
            let Some(view) = pipeline.ensure_texture(device, queue, item) else {
                continue;
            };
            let is_srgb = pipeline.tex_format.is_srgb();
            let bytes = pack_uniforms(bounds, item, self.mode, is_srgb, self.color_adjust);
            let ubuf = &pipeline.uniform_buffers[idx];
            queue.write_buffer(ubuf, 0, &bytes);
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("koga_shader_stage_bg"),
                layout: &pipeline.bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&pipeline.sampler) },
                ],
            });
            pipeline.prepared.push(PreparedDraw { bind_group });
        }
    }

    fn draw(&self, pipeline: &Self::Pipeline, render_pass: &mut wgpu::RenderPass<'_>) -> bool {
        if pipeline.prepared.is_empty() {
            return false;
        }
        render_pass.set_pipeline(&pipeline.pipeline);
        for item in &pipeline.prepared {
            render_pass.set_bind_group(0, &item.bind_group, &[]);
            render_pass.draw(0..6, 0..1);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_filter_classification_matches_advanced_modes() {
        assert!(!uses_shader_filter(PreviewFilter::Auto));
        assert!(!uses_shader_filter(PreviewFilter::Bilinear));
        assert!(!uses_shader_filter(PreviewFilter::Nearest));
        assert!(uses_shader_filter(PreviewFilter::SharpBilinear));
        assert!(uses_shader_filter(PreviewFilter::Bicubic));
        assert!(uses_shader_filter(PreviewFilter::Lanczos3));
        assert!(!uses_shader_stage(PreviewFilter::Auto, None));
        assert!(uses_shader_stage(PreviewFilter::Auto, Some([0.0; 12])));
    }

    #[test]
    fn color_adjust_uniform_packs_neutral_and_active_ranges() {
        let neutral = pack_color_adjust_uniform(None);
        assert_eq!(neutral.flags[0], 0.0);
        assert_eq!(neutral.light, [1.0, 0.0, 1.0, 1.0]);
        let active =
            pack_color_adjust_uniform(Some([0.0, 50.0, -25.0, 0.0, 0.0, 0.0, 0.0, 0.0, 180.0, 100.0, 0.0, 0.0]));
        assert_eq!(active.flags[0], 1.0);
        assert_eq!(active.light, [1.0, 0.5, 0.75, 1.0]);
        assert_eq!(active.hsv, [0.5, 2.0, 1.0, 0.0]);
    }
}
