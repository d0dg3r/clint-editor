//! The wgpu engine from ADR 0002: main track plus overlays in, BGRA in main memory out.
use crate::decode::Picture;
use crate::media::{H, W};
use std::time::{Duration, Instant};

const SHADER: &str = r#"
struct Layer { rect: vec4f, opacity: f32, nv12: f32, pad: vec2f }
@group(0) @binding(0) var<uniform> layer: Layer;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var tex_y: texture_2d<f32>;
@group(0) @binding(3) var tex_u: texture_2d<f32>;
@group(0) @binding(4) var tex_v: texture_2d<f32>;
struct Out { @builtin(position) pos: vec4f, @location(0) uv: vec2f }
@vertex fn vs(@builtin(vertex_index) i: u32) -> Out {
    let c = vec2f(f32(i & 1u), f32(i >> 1u));
    let p = layer.rect.xy + c * layer.rect.zw;
    return Out(vec4f(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0), c);
}
@fragment fn fs(in: Out) -> @location(0) vec4f {
    let y = (textureSample(tex_y, samp, in.uv).r - 16.0 / 255.0) * 1.1644;
    let a = textureSample(tex_u, samp, in.uv);
    let b = textureSample(tex_v, samp, in.uv).r;
    let u = a.r - 0.5;
    let v = select(b, a.g, layer.nv12 > 0.5) - 0.5;
    let rgb = vec3f(y + 1.7927 * v, y - 0.2132 * u - 0.5329 * v, y + 2.1124 * u);
    return vec4f(clamp(rgb, vec3f(0.0), vec3f(1.0)), layer.opacity);
}
"#;

/// Position and size as fractions of the picture, and the opacity.
pub const LAYERS: [([f32; 4], f32); 3] = [
    ([0.0, 0.0, 1.0, 1.0], 1.0),
    ([0.62, 0.05, 0.35, 0.35], 1.0),
    ([0.04, 0.55, 0.40, 0.40], 0.8),
];

struct LayerGpu {
    nv12: bool,
    planes: Vec<wgpu::Texture>,
    bind: wgpu::BindGroup,
}

struct Target {
    size: (u32, u32),
    texture: wgpu::Texture,
    buffer: wgpu::Buffer,
    stride: u32,
}

#[derive(Default, Clone, Copy)]
pub struct Timing { pub upload: Duration, pub gpu_and_map: Duration, pub copy: Duration }

pub struct Compositor {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    layers: [Option<LayerGpu>; 3],
    target: Option<Target>,
    pub adapter: String,
}

impl Compositor {
    pub fn new() -> Self {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        })).expect("no GPU adapter");
        let info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Bgra8Unorm,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Compositor {
            adapter: format!("{} ({:?}, {:?})", info.name, info.backend, info.device_type),
            device, queue, pipeline, sampler, layers: [None, None, None], target: None,
        }
    }

    fn make_layer(&self, index: usize, nv12: bool) -> LayerGpu {
        use wgpu::util::DeviceExt;
        let tex = |w: usize, h: usize, format| self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[],
        });
        use wgpu::TextureFormat::{R8Unorm, Rg8Unorm};
        let mut planes = vec![tex(W, H, R8Unorm)];
        if nv12 { planes.push(tex(W / 2, H / 2, Rg8Unorm)); } else { planes.extend([tex(W / 2, H / 2, R8Unorm), tex(W / 2, H / 2, R8Unorm)]); }
        let views: Vec<_> = planes.iter().map(|t| t.create_view(&Default::default())).collect();
        let (rect, opacity) = LAYERS[index];
        let data = [rect[0], rect[1], rect[2], rect[3], opacity, nv12 as u8 as f32, 0.0, 0.0];
        let uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&data), usage: wgpu::BufferUsages::UNIFORM });
        let view = |i: usize| wgpu::BindingResource::TextureView(&views[i.min(views.len() - 1)]);
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: view(0) },
                wgpu::BindGroupEntry { binding: 3, resource: view(1) },
                wgpu::BindGroupEntry { binding: 4, resource: view(2) },
            ],
        });
        LayerGpu { nv12, planes, bind }
    }

    pub fn compose(&mut self, pictures: &[Picture; 3], size: (u32, u32)) -> (Vec<u8>, Timing) {
        let mut timing = Timing::default();
        let start = Instant::now();
        for (i, picture) in pictures.iter().enumerate() {
            if self.layers[i].as_ref().is_none_or(|l| l.nv12 != picture.is_nv12()) {
                self.layers[i] = Some(self.make_layer(i, picture.is_nv12()));
            }
            let layer = self.layers[i].as_ref().unwrap();
            for (texture, plane) in layer.planes.iter().zip(picture.planes()) {
                self.queue.write_texture(texture.as_image_copy(), plane.data,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(plane.stride as u32), rows_per_image: None }, texture.size());
            }
        }
        if self.target.as_ref().is_none_or(|t| t.size != size) {
            let stride = (size.0 * 4).next_multiple_of(256);
            self.target = Some(Target {
                size, stride,
                texture: self.device.create_texture(&wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                    mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Bgra8Unorm,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC, view_formats: &[],
                }),
                buffer: self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: None, size: (stride * size.1) as u64,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false,
                }),
            });
        }
        let target = self.target.as_ref().unwrap();
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let view = target.texture.create_view(&Default::default());
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            for layer in self.layers.iter().flatten() {
                pass.set_bind_group(0, &layer.bind, &[]);
                pass.draw(0..4, 0..1);
            }
        }
        enc.copy_texture_to_buffer(target.texture.as_image_copy(), wgpu::TexelCopyBufferInfo {
            buffer: &target.buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(target.stride), rows_per_image: None },
        }, target.texture.size());
        self.queue.submit([enc.finish()]);
        timing.upload = start.elapsed();

        let start = Instant::now();
        let slice = target.buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| r.unwrap());
        self.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        timing.gpu_and_map = start.elapsed();

        let start = Instant::now();
        let row = (size.0 * 4) as usize;
        let mut out = Vec::with_capacity(row * size.1 as usize);
        {
            let mapped = slice.get_mapped_range();
            if target.stride as usize == row { out.extend_from_slice(&mapped); }
            else { for line in mapped.chunks(target.stride as usize) { out.extend_from_slice(&line[..row]); } }
        }
        target.buffer.unmap();
        timing.copy = start.elapsed();
        (out, timing)
    }
}
