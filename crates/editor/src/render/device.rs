//! The graphics device and what is made once on it. A device that failed is dropped as a
//! whole and another one opened, so no error of the graphics card ends the program.

use super::{RenderError, backdrop, pipeline, transition};
use crate::drivers;
use crate::log::{self, Fact};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// A failure of the graphics card to be had without one, for tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsFault {
    /// What a picture needs cannot be made.
    OutOfMemory,
    /// The device is gone, as after a driver update or a crash of the driver.
    DeviceLost,
}

pub(super) struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub pipeline: wgpu::RenderPipeline,
    /// Blurs the copy behind a picture.
    pub blur: wgpu::RenderPipeline,
    /// Lays transparent pictures, such as text, on top.
    pub over: wgpu::RenderPipeline,
    /// Draws one film picture changing into another.
    pub transition: wgpu::RenderPipeline,
    pub sampler: wgpu::Sampler,
    lost: Arc<AtomicBool>,
}

/// A `Gpu` that is torn down while no other driver is set up or torn down.
pub(super) struct Device(Option<Gpu>);

impl Drop for Device {
    fn drop(&mut self) {
        let _one_at_a_time = drivers::lock();
        self.0 = None;
    }
}

impl Device {
    pub fn open() -> Result<Device, RenderError> {
        let _one_at_a_time = drivers::lock();
        #[cfg(target_os = "linux")]
        drivers::load_graphics();
        // Vulkan and DirectX 12 first: an OpenGL adapter can be offered and then fail.
        let (device, queue) = open_device(wgpu::Backends::PRIMARY)
            .or_else(|_| open_device(wgpu::Backends::all()))
            .map_err(RenderError::NoGraphics)?;
        let lost = Arc::new(AtomicBool::new(false));
        device.set_device_lost_callback({
            let lost = lost.clone();
            move |_, _| lost.store(true, Ordering::Relaxed)
        });
        // Without a handler of its own, wgpu panics. `watched` catches what a picture
        // runs into; this is for anything else.
        device.on_uncaptured_error(Arc::new({
            let lost = lost.clone();
            move |error: wgpu::Error| {
                log::fault("graphics", error);
                lost.store(true, Ordering::Relaxed);
            }
        }));
        let scopes = Scopes::open(&device);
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
        let gpu = Gpu {
            pipeline: picture_pipeline,
            over,
            blur,
            transition,
            sampler,
            lost,
            device,
            queue,
        };
        let failure = scopes.close();
        let device = Device(Some(gpu));
        match failure {
            None => Ok(device),
            Some(error) => {
                // Dropping takes the lock itself.
                drop(_one_at_a_time);
                Err(error)
            }
        }
    }

    pub fn gpu(&self) -> &Gpu {
        self.0.as_ref().expect("only taken when dropped")
    }
}

impl Gpu {
    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    /// Carries out `work` on this device, and fails if the device reports an error for
    /// any of it.
    pub fn watched<T>(
        &self,
        work: impl FnOnce() -> Result<T, RenderError>,
    ) -> Result<T, RenderError> {
        let scopes = Scopes::open(&self.device);
        let result = work();
        match scopes.close() {
            // What the device says tells more than what followed from it.
            Some(error) => Err(error),
            None => result,
        }
    }

    /// A buffer of numbers for a shader.
    pub fn uniform(&self, contents: &[u8]) -> wgpu::Buffer {
        // Filled through the queue: a buffer mapped at creation panics if it could not
        // be made.
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: contents.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&buffer, 0, contents);
        buffer
    }
}

/// Collects the errors of this thread's work on a device.
struct Scopes([wgpu::ErrorScopeGuard; 3]);

impl Scopes {
    fn open(device: &wgpu::Device) -> Scopes {
        use wgpu::ErrorFilter::{Internal, OutOfMemory, Validation};
        Scopes([OutOfMemory, Validation, Internal].map(|filter| device.push_error_scope(filter)))
    }

    /// The first error, a lack of memory before the others.
    fn close(self) -> Option<RenderError> {
        let [memory, validation, internal] = self.0;
        // The last one opened is closed first.
        let internal = pollster::block_on(internal.pop());
        let validation = pollster::block_on(validation.pop());
        let memory = pollster::block_on(memory.pop());
        if memory.is_some() {
            return Some(RenderError::OutOfMemory);
        }
        let error = validation.or(internal)?;
        Some(RenderError::NoGraphics(error.to_string()))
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
    let card = adapter.get_info();
    let driver = [card.driver, card.driver_info].join(" ");
    log::uses(
        Fact::GraphicsCard,
        &format!("{} ({}, {})", card.name, card.backend, driver.trim()),
    );
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        // Source videos may be larger than the default limit for textures. Nothing else
        // is raised: asking for all an adapter offers fails on some drivers.
        required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
        ..Default::default()
    }))
    .map_err(|e| e.to_string())
}
