//! The wgpu engine: composes the picture of a film into main memory (ADR 0002).
//! Preview and export both use it.

use crate::animation::Motion;
use crate::framing::{Borders, fills};
use crate::look::{Effect, Look};
use crate::media::frame::{Curve, Frame, Orientation, Plane};
use crate::text::{Setting, TextLayer, Typesetter};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, PoisonError};

mod backdrop;
mod device;
mod transition;

pub use device::GraphicsFault;
use device::{Device, Gpu};

pub(crate) use transition::ClipPicture;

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
    /// The graphics card has no memory left, at least for now.
    OutOfMemory,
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
    /// 0 for an ordinary picture, 1 for HLG, 2 for PQ.
    hdr: u32,
    /// For HDR: turns the two bytes of a sample into its value in 10 bits.
    ten_bit: f32,
    /// Left, top, width and height of the part of the picture drawn into `rect`.
    part: [f32; 4],
    /// 1 while the part moves: what each pixel covers is averaged then.
    moving: u32,
    /// The size of the whole is a multiple of 16 bytes.
    pad: [u32; 3],
}

/// The planes of a picture that never changes, such as a photo's, on the graphics card:
/// uploaded the first time it is drawn, and drawn again from there. It belongs to that one
/// picture and goes with it; clones share it.
#[derive(Clone, Default)]
pub(crate) struct Uploaded(Arc<Mutex<Option<Planes>>>);

/// Textures, and the device that holds them.
type Planes = (wgpu::Device, Arc<[wgpu::TextureView]>);

/// The picture of a clip and how it is to be drawn.
pub(crate) struct Source<'a> {
    pub(crate) frame: &'a Frame,
    pub(crate) orientation: Orientation,
    /// Left, top, width and height of the part that is shown, as fractions of the picture
    /// turned by `orientation`. It is placed as a picture of its shape would be.
    pub(crate) part: [f32; 4],
    /// Whether the part moves from picture to picture.
    pub(crate) moving: bool,
    /// Where to keep the picture's planes, if it is the same every time.
    pub(crate) uploaded: Option<&'a Uploaded>,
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
    /// `None` after the device failed, until the next picture opens another.
    device: Mutex<Option<Arc<Device>>>,
    typesetter: Mutex<Typesetter>,
    /// See `GraphicsFault`.
    fault: Mutex<Option<GraphicsFault>>,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Over {
    rect: [f32; 4],
    opacity: f32,
    /// The layer is written down to `top` of its height, and on to `bottom` as far as
    /// `cut` of its width: left of it, or with `from_right` right of it. What is not yet
    /// written shows `behind_colour` within `behind`, and nothing elsewhere.
    top: f32,
    bottom: f32,
    cut: f32,
    behind: [f32; 4],
    behind_colour: [f32; 4],
    from_right: u32,
    pad: [u32; 3],
}

/// A text layer and how it is to be laid on the picture.
pub(crate) struct Lettering<'a> {
    pub(crate) layer: &'a TextLayer,
    pub(crate) motion: Motion,
    /// From 0 to 1, beside that of the motion.
    pub(crate) opacity: f32,
}

impl Renderer {
    pub fn new() -> Result<Renderer, RenderError> {
        Ok(Renderer {
            device: Mutex::new(Some(Arc::new(Device::open()?))),
            typesetter: Mutex::new(Typesetter::new()),
            fault: Mutex::new(None),
        })
    }

    /// Lets the next picture fail as the graphics card would.
    pub fn inject(&self, fault: GraphicsFault) {
        *self.fault.lock().unwrap_or_else(PoisonError::into_inner) = Some(fault);
    }

    /// The device to draw with: a new one if the last failed.
    fn device(&self) -> Result<Arc<Device>, RenderError> {
        let mut held = self.device.lock().unwrap_or_else(PoisonError::into_inner);
        if held.as_ref().is_none_or(|device| device.gpu().is_lost()) {
            // Let go of the old one first: it may hold the memory that is needed.
            *held = None;
            *held = Some(Arc::new(Device::open()?));
        }
        Ok(held.clone().expect("just opened"))
    }

    /// Drops a device that failed, unless another one has taken its place already.
    fn discard(&self, failed: &Arc<Device>) {
        let mut held = self.device.lock().unwrap_or_else(PoisonError::into_inner);
        if held.as_ref().is_some_and(|d| Arc::ptr_eq(d, failed)) {
            *held = None;
        }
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

    /// The film picture in `size`: the clip's picture, the overlays on it and the text
    /// layers on top, both in their order, each with its opacity.
    pub(crate) fn compose(
        &self,
        clip: ClipPicture<'_>,
        overlays: &[Laid<'_>],
        texts: &[Lettering<'_>],
        size: Size,
    ) -> Result<Picture, RenderError> {
        self.render(size, |gpu, encoder, target| {
            gpu.draw_picture(encoder, target, clip, overlays, texts, size)
        })
    }

    /// Has `draw` fill a picture of `size` and reads it back into main memory. A device
    /// that fails at this is given up, and the next picture gets a new one.
    fn render(
        &self,
        size: Size,
        draw: impl FnOnce(
            &Gpu,
            &mut wgpu::CommandEncoder,
            &wgpu::TextureView,
        ) -> Result<(), RenderError>,
    ) -> Result<Picture, RenderError> {
        let device = self.device()?;
        let fault = self
            .fault
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let result = device.gpu().read_back(size, fault, draw);
        if matches!(
            result,
            Err(RenderError::NoGraphics(_) | RenderError::OutOfMemory)
        ) {
            self.discard(&device);
        }
        result
    }
}

impl Gpu {
    fn read_back(
        &self,
        size: Size,
        fault: Option<GraphicsFault>,
        draw: impl FnOnce(
            &Gpu,
            &mut wgpu::CommandEncoder,
            &wgpu::TextureView,
        ) -> Result<(), RenderError>,
    ) -> Result<Picture, RenderError> {
        if !self.fits(size.width, size.height) {
            return Err(RenderError::UnsupportedSize);
        }
        if fault == Some(GraphicsFault::DeviceLost) {
            self.device.destroy();
        }
        let result = self.watched(|| {
            let extent = wgpu::Extent3d {
                width: size.width,
                height: size.height,
                depth_or_array_layers: 1,
            };
            let target = self.device.create_texture(&wgpu::TextureDescriptor {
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
            let mut bytes = u64::from(stride) * u64::from(size.height);
            // More than the device gives: nothing is taken, and the buffer is unusable,
            // as it is when there is no memory left.
            if fault == Some(GraphicsFault::OutOfMemory) {
                bytes = self.device.limits().max_buffer_size + 4;
            }
            let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: bytes,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });

            let mut encoder = self.device.create_command_encoder(&Default::default());
            draw(self, &mut encoder, &target.create_view(&Default::default()))?;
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
            self.queue.submit([encoder.finish()]);

            let slice = readback.slice(..);
            let (sender, receiver) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
            let lost = |e: &dyn std::fmt::Display| RenderError::NoGraphics(e.to_string());
            self.device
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
        });
        match result {
            Err(_) if fault == Some(GraphicsFault::OutOfMemory) => Err(RenderError::OutOfMemory),
            result => result,
        }
    }

    /// Whether the graphics device can hold a picture of this size.
    fn fits(&self, width: u32, height: u32) -> bool {
        let limit = self.device.limits().max_texture_dimension_2d;
        width > 0 && height > 0 && width <= limit && height <= limit
    }

    /// Draws what `compose` describes into `target`, a picture of `size`.
    fn draw_picture(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip: ClipPicture<'_>,
        overlays: &[Laid<'_>],
        texts: &[Lettering<'_>],
        size: Size,
    ) -> Result<(), RenderError> {
        let gpu = self;
        let ClipPicture {
            background,
            source,
            words,
        } = clip;
        let mut layer = None;
        // What the blurred copy behind the picture is made from.
        let mut behind = None;
        if let Some(source) = source {
            let Source {
                frame,
                orientation,
                part,
                moving,
                uploaded,
                borders,
                look,
                number,
            } = source;
            let (width, height) = frame.size();
            if !self.fits(width, height) {
                return Err(RenderError::UnsupportedSize);
            }
            let shape = shape(frame, orientation) * part[2] / part[3];
            let filled = fills(shape, size.width as f32 / size.height as f32);
            let cover = filled || borders == Borders::Crop;
            let planes = self.planes(frame, uploaded);
            let draw = |cover| {
                let rect = place(shape, cover, size);
                self.layer(
                    frame,
                    &planes,
                    orientation,
                    part,
                    moving,
                    rect,
                    look,
                    number,
                    size,
                    None,
                )
            };
            layer = Some(draw(cover));
            if !filled && borders == Borders::Blur {
                behind = Some(draw(true));
            }
        }
        let words = words.map(|layer| Lettering {
            layer,
            motion: Motion::STILL,
            opacity: 1.0,
        });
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
                    &self.planes(overlay.frame, None),
                    overlay.orientation,
                    WHOLE,
                    false,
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
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(0..4, 0..1);
        }
    }

    /// Uploads text layers to be drawn over a film of size `film`.
    fn text_bindings(
        &self,
        texts: &[Lettering<'_>],
        film: Size,
    ) -> Result<Vec<wgpu::BindGroup>, RenderError> {
        texts
            .iter()
            .map(|text| {
                let size = text.layer.size;
                if !self.fits(size.width, size.height) {
                    return Err(RenderError::UnsupportedSize);
                }
                Ok(self.text_binding(text, film))
            })
            .collect()
    }

    fn draw_texts(&self, pass: &mut wgpu::RenderPass, texts: &[wgpu::BindGroup]) {
        for bind_group in texts {
            pass.set_pipeline(&self.over);
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(0..4, 0..1);
        }
    }

    /// The planes of a frame on this device, taken from `kept` if they are there.
    fn planes(&self, frame: &Frame, kept: Option<&Uploaded>) -> Arc<[wgpu::TextureView]> {
        let upload = || frame.planes().iter().map(|p| self.upload(p)).collect();
        let Some(Uploaded(kept)) = kept else {
            return upload();
        };
        let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((device, planes)) = kept.as_ref()
            && *device == self.device
        {
            return planes.clone();
        }
        let planes: Arc<[_]> = upload();
        *kept = Some((self.device.clone(), planes.clone()));
        planes
    }

    /// Describes how to draw its `part` into `rect`, fractions of the
    /// film.
    /// `overlay` is the opacity of an overlay, which also shows through where it is
    /// transparent; the picture of a clip does not.
    #[allow(clippy::too_many_arguments)]
    fn layer(
        &self,
        frame: &Frame,
        views: &[wgpu::TextureView],
        orientation: Orientation,
        part: [f32; 4],
        moving: bool,
        rect: [f32; 4],
        look: Look,
        number: u64,
        film: Size,
        overlay: Option<f32>,
    ) -> wgpu::BindGroup {
        let gpu = self;
        let colours = frame.colours();
        let (kr, kb) = (colours.kr, colours.kb);
        let kg = 1.0 - kr - kb;
        let hdr = match frame.curve() {
            None => 0,
            Some(Curve::Hlg) => 1,
            Some(Curve::Pq) => 2,
        };
        // HDR samples reach the shader as 10-bit values, others as fractions of 255.
        let range = if hdr != 0 {
            if colours.full_range {
                [0.0, 1.0 / 1023.0, 512.0, 1.0 / 1023.0]
            } else {
                [64.0, 1.0 / 876.0, 512.0, 1.0 / 896.0]
            }
        } else if colours.full_range {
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
            hdr,
            ten_bit: frame.ten_bit_factor(),
            part,
            moving: moving.into(),
            pad: [0; 3],
        };
        let uniform = gpu.uniform(bytemuck::bytes_of(&uniform));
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
    fn text_binding(&self, lettering: &Lettering<'_>, film: Size) -> wgpu::BindGroup {
        let gpu = self;
        let Lettering {
            layer: text,
            motion,
            opacity,
        } = *lettering;
        let picture = self.upload_texture(
            text.size,
            wgpu::TextureFormat::Rgba8Unorm,
            &text.rgba,
            text.size.width * 4,
        );
        let (width, height) = (film.width as f32, film.height as f32);
        let (own_width, own_height) = (text.size.width as f32, text.size.height as f32);
        // About its middle, and from below.
        let grown = (motion.scale - 1.0) / 2.0;
        let below = motion.below * width.min(height);
        let written = written(text, motion.typed);
        let (behind, behind_colour) = text.behind.unwrap_or_default();
        let uniform = Over {
            rect: [
                (text.left as f32 - grown * own_width) / width,
                (text.top as f32 - grown * own_height + below) / height,
                own_width * motion.scale / width,
                own_height * motion.scale / height,
            ],
            opacity: opacity * motion.opacity,
            top: written.top / own_height,
            bottom: written.bottom / own_height,
            cut: written.cut / own_width,
            behind: [
                behind[0] / own_width,
                behind[1] / own_height,
                behind[2] / own_width,
                behind[3] / own_height,
            ],
            behind_colour,
            from_right: written.from_right.into(),
            pad: [0; 3],
        };
        let uniform = gpu.uniform(bytemuck::bytes_of(&uniform));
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
        // The bytes go up as they are. The shader puts 16-bit samples together itself:
        // textures of 16 bits are not to be had on every device.
        let format = match plane.bytes_per_texel {
            4 => wgpu::TextureFormat::Rgba8Unorm,
            2 => wgpu::TextureFormat::Rg8Unorm,
            _ => wgpu::TextureFormat::R8Unorm,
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
        let gpu = self;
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

/// How far a layer is written: everything above `top`, and down to `bottom` on one side
/// of `cut`, in the layer's pixels.
struct Written {
    top: f32,
    bottom: f32,
    cut: f32,
    from_right: bool,
}

/// How far `layer` is written with its first `typed` characters.
fn written(layer: &TextLayer, typed: Option<usize>) -> Written {
    let whole = Written {
        top: f32::MAX,
        bottom: f32::MAX,
        cut: 0.0,
        from_right: false,
    };
    let Some(typed) = typed else {
        return whole;
    };
    // The first line that is not finished.
    let Some((index, line)) = layer
        .lines
        .iter()
        .enumerate()
        .find(|(_, line)| typed < line.first + line.ends.len())
    else {
        return whole;
    };
    let count = typed.saturating_sub(line.first);
    let cut = match count.checked_sub(1) {
        Some(last) => line.ends[last],
        None if line.rtl => f32::MAX,
        None => f32::MIN,
    };
    Written {
        // The first and last lines reach to the edges, with what sticks out of them.
        top: if index == 0 { 0.0 } else { line.top },
        bottom: if index + 1 == layer.lines.len() {
            f32::MAX
        } else {
            line.bottom
        },
        cut,
        from_right: line.rtl,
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

/// All of a picture.
const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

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

/// Where a whole picture of this size lies in a film without blurred or cut borders.
pub(crate) fn whole(picture: Size, film: Size) -> [f32; 4] {
    let shape = picture.width as f32 / picture.height as f32;
    place(
        shape,
        fills(shape, film.width as f32 / film.height as f32),
        film,
    )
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
