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

/// Has the graphics driver loaded by a thread that never ends, and keeps it loaded. Call it
/// before the first use of wgpu, with the guard held.
///
/// NVIDIA's driver (seen with 620.85.02 on Linux) deadlocks when the thread that loaded it
/// ends while another one closes a device: closing holds a mutex of the driver and waits for
/// a helper thread to end, that one spins on a lock held by the thread that loaded the
/// driver, and this one waits for the mutex. The guard cannot prevent it, because the driver
/// does this when a thread is already past all Rust code.
#[cfg(target_os = "linux")]
pub fn load_graphics() {
    static LOADED: std::sync::Once = std::sync::Once::new();
    LOADED.call_once(|| {
        let (loaded, wait) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new().name("graphics driver".into());
        let started = thread.spawn(move || {
            let descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
            // While there is an instance, the driver is not unloaded.
            let _instance = wgpu::Instance::new(descriptor);
            let _ = loaded.send(());
            loop {
                std::thread::park();
            }
        });
        // Without the thread, the driver is loaded by whoever uses it first.
        if started.is_ok() {
            let _ = wait.recv();
        }
    });
}
