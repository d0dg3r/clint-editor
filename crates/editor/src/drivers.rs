//! Graphics drivers are set up and torn down one at a time in the whole program.
//!
//! wgpu and FFmpeg both load the drivers of the system, which are not safe to initialise
//! from several threads at once. Seen with NVIDIA on Linux: a deadlock between CUDA and
//! the VA-API driver, and a crash inside the Vulkan loader. Hold this guard while creating
//! or destroying anything that loads a driver.

use std::sync::{Mutex, MutexGuard, PoisonError};

static DRIVERS: Mutex<()> = Mutex::new(());

pub fn lock() -> MutexGuard<'static, ()> {
    DRIVERS.lock().unwrap_or_else(PoisonError::into_inner)
}
