//! The blurred, darkened copy that shows where a picture leaves the film empty.
//!
//! The copy is first drawn like any picture, only small, so that whatever changes how a
//! clip looks shows here too. It is then blurred along its rows, along its columns, and
//! drawn large behind the picture. Its size does not follow the film's, so the blur is
//! equally wide at every resolution.

use super::{FORMAT, Renderer, Size};
use wgpu::util::DeviceExt as _;

/// The shorter side of the small copy, in pixels.
const SHORT: u32 = 270;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Pass {
    /// From one sample to the next, in the coordinates of the copy. Zero to copy as it is.
    step: [f32; 2],
    brightness: f32,
    pad: u32,
}

pub(super) fn pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::include_wgsl!("backdrop.wgsl"));
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("corner"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("colour"),
            compilation_options: Default::default(),
            targets: &[Some(FORMAT.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

impl Renderer {
    /// Prepares the blurred copy of `picture`, a layer that fills a film of size `film`.
    /// The result is drawn with `draw_backdrop`.
    pub(super) fn backdrop(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        picture: &wgpu::BindGroup,
        film: Size,
    ) -> wgpu::BindGroup {
        let size = small(film, self.gpu().device.limits().max_texture_dimension_2d);
        let [sharp, across, soft] = [(); 3].map(|()| self.canvas(size));
        draw(encoder, &sharp, &self.gpu().pipeline, picture);
        let along_rows = self.pass([1.0 / size.width as f32, 0.0], 1.0, &sharp);
        draw(encoder, &across, &self.gpu().blur, &along_rows);
        let along_columns = self.pass([0.0, 1.0 / size.height as f32], 1.0, &across);
        draw(encoder, &soft, &self.gpu().blur, &along_columns);
        // Darker than the picture, which so stands out.
        self.pass([0.0, 0.0], 0.65, &soft)
    }

    /// Fills the whole target of `pass` with a prepared backdrop.
    pub(super) fn draw_backdrop(&self, pass: &mut wgpu::RenderPass, backdrop: &wgpu::BindGroup) {
        pass.set_pipeline(&self.gpu().blur);
        pass.set_bind_group(0, backdrop, &[]);
        pass.draw(0..4, 0..1);
    }

    /// An empty picture to draw into and read from.
    pub(super) fn canvas(&self, size: Size) -> wgpu::TextureView {
        let texture = self.gpu().device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: size.width,
                height: size.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        texture.create_view(&Default::default())
    }

    fn pass(&self, step: [f32; 2], brightness: f32, source: &wgpu::TextureView) -> wgpu::BindGroup {
        let gpu = self.gpu();
        let uniform = Pass {
            step,
            brightness,
            pad: 0,
        };
        let uniform = gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: bytemuck::bytes_of(&uniform),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &gpu.blur.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&gpu.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(source),
                },
            ],
        })
    }
}

/// The size of the small copy, in the shape of the film.
fn small(film: Size, limit: u32) -> Size {
    let shorter = u64::from(film.width.min(film.height).max(1));
    let side = |side: u32| {
        let scaled = u64::from(side) * u64::from(SHORT) / shorter;
        scaled.clamp(1, u64::from(limit)) as u32
    };
    Size {
        width: side(film.width),
        height: side(film.height),
    }
}

/// Fills `target` with one layer.
fn draw(
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    bind_group: &wgpu::BindGroup,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind_group, &[]);
    pass.draw(0..4, 0..1);
}
