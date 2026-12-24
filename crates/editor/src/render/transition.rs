//! The picture during a transition: the two clips are each composed as they would be on
//! their own, on the graphics card, and then drawn into one. Texts go on top of that.

use super::{Picture, RenderError, Renderer, Size, Source};
use crate::text::TextLayer;
use crate::transition::TransitionKind;
use wgpu::util::DeviceExt as _;

/// The picture of one clip: its source on a background, and the words of a title card.
pub(crate) struct Scene<'a> {
    pub(crate) background: [u8; 3],
    pub(crate) source: Option<Source<'a>>,
    pub(crate) words: Option<&'a TextLayer>,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Blend {
    progress: f32,
    kind: u32,
    aspect: f32,
    pad: u32,
}

pub(super) fn pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::include_wgsl!("transition.wgsl"));
    super::pipeline(device, &module, None)
}

/// How the shader knows the transitions.
fn kind_number(kind: TransitionKind) -> u32 {
    match kind {
        TransitionKind::Fade => 0,
        TransitionKind::ThroughBlack => 1,
        TransitionKind::Wipe => 2,
        TransitionKind::SlideIn => 3,
        TransitionKind::Push => 4,
        TransitionKind::Circle => 5,
        TransitionKind::Zoom => 6,
        TransitionKind::Blur => 7,
    }
}

impl Renderer {
    /// The film picture in `size` while `from` changes into `to`, `progress` of the way
    /// from 0 to 1, with the text layers on top.
    pub(crate) fn transition(
        &self,
        from: Scene<'_>,
        to: Scene<'_>,
        kind: TransitionKind,
        progress: f32,
        texts: &[(&TextLayer, f32)],
        size: Size,
    ) -> Result<Picture, RenderError> {
        self.render(size, |encoder, target| {
            let [old, new] = [(); 2].map(|()| self.canvas(size));
            for (scene, canvas) in [(from, &old), (to, &new)] {
                let words = scene.words.map(|words| (words, 1.0));
                self.draw_picture(
                    encoder,
                    canvas,
                    scene.background,
                    scene.source,
                    words.as_slice(),
                    size,
                )?;
            }
            let blend = self.blend(kind, progress, &old, &new, size);
            let texts = self.text_bindings(texts, size)?;
            let mut pass = super::begin_pass(encoder, target, wgpu::Color::BLACK);
            pass.set_pipeline(&self.gpu().transition);
            pass.set_bind_group(0, &blend, &[]);
            pass.draw(0..4, 0..1);
            self.draw_texts(&mut pass, &texts);
            Ok(())
        })
    }

    fn blend(
        &self,
        kind: TransitionKind,
        progress: f32,
        old: &wgpu::TextureView,
        new: &wgpu::TextureView,
        size: Size,
    ) -> wgpu::BindGroup {
        let gpu = self.gpu();
        let uniform = Blend {
            progress: progress.clamp(0.0, 1.0),
            kind: kind_number(kind),
            aspect: size.width as f32 / size.height as f32,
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
            layout: &gpu.transition.get_bind_group_layout(0),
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
                    resource: wgpu::BindingResource::TextureView(old),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(new),
                },
            ],
        })
    }
}
