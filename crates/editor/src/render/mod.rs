//! The wgpu engine: composes the picture of a film into main memory (ADR 0002).
//! Preview and export both use it.

use crate::drivers;
use crate::framing::{Borders, fills};
use crate::look::{Effect, Look};
use crate::media::frame::{Frame, Orientation, Plane};
use crate::text::{Setting, TextLayer, Typesetter};
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, PoisonError};
use wgpu::util::DeviceExt as _;

mod backdrop;
mod transition;

pub(crate) use transition::Scene;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

/// Width and height in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    /// With width and height changing places.
    pub(crate) fn turned(self) -> Size {
        Size {
            width: self.height,
            height: self.width,
        }
    }
}

/// A finished picture of the film.
#[derive(Debug, Clone)]
pub struct Picture {
    pub size: Size,
    /// Rows from top to bottom without padding; blue, green, red, alpha per pixel.
    pub bgra: Vec<u8>,
    /// How the graphics card was used to decode the source, `None` for the CPU or black.
    pub hardware_decoder: Option<&'static str>,
}

/// Why the picture could not be composed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderError {
    /// Neither a graphics card nor a software renderer is usable.
    NoGraphics(String),
    /// The requested or a source picture is empty or too large for the graphics device.
    UnsupportedSize,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Layer {
    rect: [f32; 4],
    turn: [[f32; 2]; 2],
    range: [f32; 4],
    matrix: [f32; 4],
    /// Brightness, contrast and saturation from -1 to 1, and the width of the picture in
    /// relation to its height.
    adjust: [f32; 4],
    interleaved: u32,
    /// See `effect_number`.
    effect: u32,
    /// Picks the grain and scratches of this picture.
    number: u32,
    /// Width per height of the part of the picture that is within the film.
    seen: f32,
    opacity: f32,
    /// Whether what is transparent in the picture lets through what lies behind it.
    alpha: u32,
    pad: [u32; 2],
}

/// The picture of a clip and how it is to be drawn.
pub(crate) struct Source<'a> {
    pub(crate) frame: &'a Frame,
    pub(crate) orientation: Orientation,
    /// What is seen where the picture does not fill the film.
    pub(crate) borders: Borders,
    /// Changes the picture and its blurred copy only, not the background or the texts.
    pub(crate) look: Look,
    /// Which picture of the source this is, for grain and scratches.
    pub(crate) number: u64,
}

/// The picture of an overlay: laid whole into a rectangle, see through where it is
/// transparent.
pub(crate) struct Laid<'a> {
    pub(crate) frame: &'a Frame,
    pub(crate) orientation: Orientation,
    /// Left, top, width and height as fractions of the film.
    pub(crate) rect: [f32; 4],
    /// From 0 to 1.
    pub(crate) opacity: f32,
}

pub struct Renderer {
    /// `None` only while being dropped.
    gpu: Option<Gpu>,
    typesetter: Mutex<Typesetter>,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Over {
    rect: [f32; 4],
    opacity: f32,
    pad: [f32; 3],
}

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    /// Blurs the copy behind a picture.
    blur: wgpu::RenderPipeline,
    /// Lays transparent pictures, such as text, on top.
    over: wgpu::RenderPipeline,
    /// Draws one film picture changing into another.
    transition: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
}

impl Drop for Renderer {
    fn drop(&mut self) {
        let _one_at_a_time = drivers::lock();
        self.gpu = None;
    }
}

impl Renderer {
    pub fn new() -> Result<Renderer, RenderError> {
        let _one_at_a_time = drivers::lock();
        // Vulkan and DirectX 12 first: an OpenGL adapter can be offered and then fail.
        let (device, queue) = open_device(wgpu::Backends::PRIMARY)
            .or_else(|_| open_device(wgpu::Backends::all()))
            .map_err(RenderError::NoGraphics)?;
        let module = device.create_shader_module(wgpu::include_wgsl!("picture.wgsl"));
        let blend = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let picture_pipeline = pipeline(&device, &module, blend);
        let module = device.create_shader_module(wgpu::include_wgsl!("over.wgsl"));
        let over = pipeline(&device, &module, blend);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let blur = backdrop::pipeline(&device);
        let transition = transition::pipeline(&device);
        Ok(Renderer {
            gpu: Some(Gpu {
                device,
                queue,
                pipeline: picture_pipeline,
                over,
                blur,
                transition,
                sampler,
            }),
            typesetter: Mutex::new(Typesetter::new()),
        })
    }

    fn gpu(&self) -> &Gpu {
        self.gpu.as_ref().expect("only taken when dropped")
    }

    /// The layer showing words on a film picture of `size`, see `Typesetter::draw`.
    pub fn text(&self, setting: &Setting<'_>, size: Size) -> Option<TextLayer> {
        self.typesetter().draw(setting, size)
    }

    /// See `Typesetter::area`.
    pub fn text_area(&self, setting: &Setting<'_>, size: Size) -> Option<[f32; 4]> {
        self.typesetter().area(setting, size)
    }

    fn typesetter(&self) -> std::sync::MutexGuard<'_, Typesetter> {
        self.typesetter
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The film picture in `size`: the clip's scene, the overlays on it and the text
    /// layers on top, both in their order, each with its opacity.
    pub(crate) fn compose(
        &self,
        scene: Scene<'_>,
        overlays: &[Laid<'_>],
        texts: &[(&TextLayer, f32)],
        size: Size,
    ) -> Result<Picture, RenderError> {
        self.render(size, |encoder, target| {
            self.draw_picture(encoder, target, scene, overlays, texts, size)
        })
    }

    /// Has `draw` fill a picture of `size` and reads it back into main memory.
    fn render(
        &self,
        size: Size,
        draw: impl FnOnce(&mut wgpu::CommandEncoder, &wgpu::TextureView) -> Result<(), RenderError>,
    ) -> Result<Picture, RenderError> {
        let gpu = self.gpu();
        if !self.fits(size.width, size.height) {
            return Err(RenderError::UnsupportedSize);
        }
        let extent = wgpu::Extent3d {
            width: size.width,
            height: size.height,
            depth_or_array_layers: 1,
        };
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let row = size.width * 4;
        let stride = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(stride) * u64::from(size.height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        draw(&mut encoder, &target.create_view(&Default::default()))?;
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            extent,
        );
        gpu.queue.submit([encoder.finish()]);

        let slice = readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        let lost = |e: &dyn std::fmt::Display| RenderError::NoGraphics(e.to_string());
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| lost(&e))?;
        receiver
            .recv()
            .map_err(|e| lost(&e))?
            .map_err(|e| lost(&e))?;
        // Row by row, so that unoptimised builds also copy whole rows at once.
        let mut bgra = Vec::with_capacity(row as usize * size.height as usize);
        for line in slice.get_mapped_range().chunks(stride as usize) {
            bgra.extend_from_slice(&line[..row as usize]);
        }
        Ok(Picture {
            size,
            bgra,
            hardware_decoder: None,
        })
    }

    /// Whether the graphics device can hold a picture of this size.
    fn fits(&self, width: u32, height: u32) -> bool {
        let limit = self.gpu().device.limits().max_texture_dimension_2d;
        width > 0 && height > 0 && width <= limit && height <= limit
    }

    /// Draws what `compose` describes into `target`, a picture of `size`.
    fn draw_picture(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        scene: Scene<'_>,
        overlays: &[Laid<'_>],
        texts: &[(&TextLayer, f32)],
        size: Size,
    ) -> Result<(), RenderError> {
        let gpu = self.gpu();
        let Scene {
            background,
            source,
            words,
        } = scene;
        let mut layer = None;
        // What the blurred copy behind the picture is made from.
        let mut behind = None;
        if let Some(source) = source {
            let Source {
                frame,
                orientation,
                borders,
                look,
                number,
            } = source;
            let (width, height) = frame.size();
            if !self.fits(width, height) {
                return Err(RenderError::UnsupportedSize);
            }
            let shape = shape(frame, orientation);
            let filled = fills(shape, size.width as f32 / size.height as f32);
            let cover = filled || borders == Borders::Crop;
            let draw = |cover| {
                let rect = place(shape, cover, size);
                self.layer(frame, orientation, rect, look, number, size, None)
            };
            layer = Some(draw(cover));
            if !filled && borders == Borders::Blur {
                behind = Some(draw(true));
            }
        }
        let words = words.map(|words| (words, 1.0));
        let words = self.text_bindings(words.as_slice(), size)?;
        let overlays = self.overlay_bindings(overlays, size)?;
        let texts = self.text_bindings(texts, size)?;
        let backdrop = behind.map(|copy| self.backdrop(encoder, &copy, size));
        let mut pass = begin_pass(encoder, target, clear_colour(background));
        if let Some(backdrop) = &backdrop {
            self.draw_backdrop(&mut pass, backdrop);
        }
        if let Some(bind_group) = &layer {
            pass.set_pipeline(&gpu.pipeline);
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(0..4, 0..1);
        }
        // The words of a title card are part of the clip, so the overlays lie over them.
        self.draw_texts(&mut pass, &words);
        self.draw_overlays(&mut pass, &overlays);
        self.draw_texts(&mut pass, &texts);
        Ok(())
    }

    /// Uploads the pictures of overlays to be laid on a film of size `film`.
    fn overlay_bindings(
        &self,
        overlays: &[Laid<'_>],
        film: Size,
    ) -> Result<Vec<wgpu::BindGroup>, RenderError> {
        overlays
            .iter()
            .map(|overlay| {
                let (width, height) = overlay.frame.size();
                if !self.fits(width, height) {
                    return Err(RenderError::UnsupportedSize);
                }
                Ok(self.layer(
                    overlay.frame,
                    overlay.orientation,
                    overlay.rect,
                    Look::default(),
                    0,
                    film,
                    Some(overlay.opacity),
                ))
            })
            .collect()
    }

    fn draw_overlays(&self, pass: &mut wgpu::RenderPass, overlays: &[wgpu::BindGroup]) {
        for bind_group in overlays {
            pass.set_pipeline(&self.gpu().pipeline);
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(0..4, 0..1);
        }
    }

    /// Uploads text layers to be drawn over a film of size `film`.
    fn text_bindings(
        &self,
        texts: &[(&TextLayer, f32)],
        film: Size,
    ) -> Result<Vec<wgpu::BindGroup>, RenderError> {
        texts
            .iter()
            .map(|&(text, opacity)| {
                if !self.fits(text.size.width, text.size.height) {
                    return Err(RenderError::UnsupportedSize);
                }
                Ok(self.text_binding(text, opacity, film))
            })
            .collect()
    }

    fn draw_texts(&self, pass: &mut wgpu::RenderPass, texts: &[wgpu::BindGroup]) {
        for bind_group in texts {
            pass.set_pipeline(&self.gpu().over);
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(0..4, 0..1);
        }
    }

    /// Uploads a frame and describes how to draw it into `rect`, fractions of the film.
    /// `overlay` is the opacity of an overlay, which also shows through where it is
    /// transparent; the picture of a clip does not.
    #[allow(clippy::too_many_arguments)]
    fn layer(
        &self,
        frame: &Frame,
        orientation: Orientation,
        rect: [f32; 4],
        look: Look,
        number: u64,
        film: Size,
        overlay: Option<f32>,
    ) -> wgpu::BindGroup {
        let gpu = self.gpu();
        let views: Vec<_> = frame.planes().iter().map(|p| self.upload(p)).collect();
        let colours = frame.colours();
        let (kr, kb) = (colours.kr, colours.kb);
        let kg = 1.0 - kr - kb;
        let range = if colours.full_range {
            [0.0, 1.0, 128.0 / 255.0, 1.0]
        } else {
            [16.0 / 255.0, 255.0 / 219.0, 128.0 / 255.0, 255.0 / 224.0]
        };
        // In film pixels, so that both numbers are the shapes as they appear.
        let (width, height) = (film.width as f32, film.height as f32);
        let aspect = (rect[2] * width) / (rect[3] * height);
        let seen = (rect[2].min(1.0) * width) / (rect[3].min(1.0) * height);
        let share = |value: i8| f32::from(value) / 100.0;
        let adjust = [
            share(look.adjustments.brightness),
            share(look.adjustments.contrast),
            share(look.adjustments.saturation),
            aspect,
        ];
        let uniform = Layer {
            rect,
            adjust,
            effect: effect_number(look.effect),
            number: number as u32,
            turn: orientation.0,
            range,
            matrix: [
                2.0 * (1.0 - kr),
                2.0 * kb * (1.0 - kb) / kg,
                2.0 * kr * (1.0 - kr) / kg,
                2.0 * (1.0 - kb),
            ],
            interleaved: frame.interleaved_chroma().into(),
            seen,
            opacity: overlay.unwrap_or(1.0),
            alpha: (overlay.is_some() && frame.has_alpha()).into(),
            pad: [0; 2],
        };
        let uniform = gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: bytemuck::bytes_of(&uniform),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        // Not every picture has a third and fourth plane; the shader ignores those then.
        let plane = |i: usize| wgpu::BindingResource::TextureView(&views[i.min(views.len() - 1)]);
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &gpu.pipeline.get_bind_group_layout(0),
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
                    resource: plane(0),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: plane(1),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: plane(2),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: plane(3),
                },
            ],
        })
    }

    /// Uploads a text layer and describes where to draw it.
    fn text_binding(&self, text: &TextLayer, opacity: f32, film: Size) -> wgpu::BindGroup {
        let gpu = self.gpu();
        let picture = self.upload_texture(
            text.size,
            wgpu::TextureFormat::Rgba8Unorm,
            &text.rgba,
            text.size.width * 4,
        );
        let (width, height) = (film.width as f32, film.height as f32);
        let uniform = Over {
            rect: [
                text.left as f32 / width,
                text.top as f32 / height,
                text.size.width as f32 / width,
                text.size.height as f32 / height,
            ],
            opacity,
            pad: [0.0; 3],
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
            layout: &gpu.over.get_bind_group_layout(0),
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
                    resource: wgpu::BindingResource::TextureView(&picture),
                },
            ],
        })
    }

    fn upload(&self, plane: &Plane<'_>) -> wgpu::TextureView {
        let size = Size {
            width: plane.width,
            height: plane.height,
        };
        let format = if plane.bytes_per_texel == 2 {
            wgpu::TextureFormat::Rg8Unorm
        } else {
            wgpu::TextureFormat::R8Unorm
        };
        self.upload_texture(size, format, plane.data, plane.stride)
    }

    fn upload_texture(
        &self,
        size: Size,
        format: wgpu::TextureFormat,
        data: &[u8],
        stride: u32,
    ) -> wgpu::TextureView {
        let gpu = self.gpu();
        let size = wgpu::Extent3d {
            width: size.width,
            height: size.height,
            depth_or_array_layers: 1,
        };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            texture.as_image_copy(),
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: None,
            },
            size,
        );
        texture.create_view(&Default::default())
    }
}

fn pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: None,
        vertex: wgpu::VertexState {
            module,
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
            module,
            entry_point: Some("colour"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: FORMAT,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Starts a pass that draws into `target`, cleared to `colour` first.
fn begin_pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    colour: wgpu::Color,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(colour),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    })
}

/// The target is not sRGB, so the numbers go in as they are.
fn clear_colour([r, g, b]: [u8; 3]) -> wgpu::Color {
    wgpu::Color {
        r: f64::from(r) / 255.0,
        g: f64::from(g) / 255.0,
        b: f64::from(b) / 255.0,
        a: 1.0,
    }
}

fn open_device(backends: wgpu::Backends) -> Result<(wgpu::Device, wgpu::Queue), String> {
    // Honours WGPU_BACKEND and friends.
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    descriptor.backends &= backends;
    let instance = wgpu::Instance::new(descriptor);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .map_err(|e| e.to_string())?;
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        // Source videos may be larger than the default limit for textures. Nothing else
        // is raised: asking for all an adapter offers fails on some drivers.
        required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
        ..Default::default()
    }))
    .map_err(|e| e.to_string())
}

/// How the shader knows the effects.
fn effect_number(effect: Option<Effect>) -> u32 {
    match effect {
        None => 0,
        Some(Effect::BlackAndWhite) => 1,
        Some(Effect::Sepia) => 2,
        Some(Effect::Warm) => 3,
        Some(Effect::Cool) => 4,
        Some(Effect::Vivid) => 5,
        Some(Effect::Faded) => 6,
        Some(Effect::FilmNoir) => 7,
        Some(Effect::OldFilm) => 8,
        Some(Effect::Soft) => 9,
        Some(Effect::Dream) => 10,
    }
}

/// The width of a picture per height, as it is meant to be seen.
fn shape(frame: &Frame, orientation: Orientation) -> f32 {
    let (width, height) = frame.size();
    let shape = width as f32 * frame.pixel_aspect() / height as f32;
    if orientation.swaps_sides() {
        1.0 / shape
    } else {
        shape
    }
}

/// Where a picture of this shape lies in the middle of the film: as large as it can be
/// while it is whole, or with `cover` as small as it can be while it fills the film. Left,
/// top, width and height as fractions of the film.
fn place(shape: f32, cover: bool, film: Size) -> [f32; 4] {
    let relative = shape / (film.width as f32 / film.height as f32);
    let (w, h) = if (relative > 1.0) == cover {
        (relative, 1.0)
    } else {
        (1.0, 1.0 / relative)
    };
    [(1.0 - w) / 2.0, (1.0 - h) / 2.0, w, h]
}
