//! One wgpu instance, adapter, device and queue for the whole process: egui and
//! `vello_gpu` both draw on this device, so the board texture never leaves the GPU.
//! Native backends only (Metal, Vulkan, DX12).
use crate::guard::{guarded, Panic};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    lost: Arc<AtomicBool>,
}

pub const BACKENDS: wgpu::Backends = wgpu::Backends::METAL
    .union(wgpu::Backends::VULKAN)
    .union(wgpu::Backends::DX12);

pub fn instance() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: BACKENDS,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    })
}

impl Gpu {
    /// Adapter and device on `instance`, compatible with `surface` when one is given.
    pub fn new(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, String> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            ..Default::default()
        }))
        .map_err(|e| format!("adapter: {e}"))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("fagent-desktop"),
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|e| format!("device: {e}"))?;
        device.on_uncaptured_error(Arc::new(|e: wgpu::Error| {
            eprintln!("wgpu error: {e}");
        }));
        let lost = Arc::new(AtomicBool::new(false));
        let set = lost.clone();
        device.set_device_lost_callback(move |reason, message| {
            eprintln!("The GPU was lost ({reason:?}): {message}");
            set.store(true, Ordering::Relaxed);
        });
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            lost,
        })
    }

    /// The device is gone, and everything on it: a driver restarted, or the GPU was unplugged.
    /// Nothing can be drawn until there is a new one.
    pub fn is_lost(&self) -> bool {
        // A loss that nothing ran into yet is only told here.
        let _ = self.device.poll(wgpu::PollType::Poll);
        self.lost.load(Ordering::Relaxed)
    }

    /// Runs `draw`; `None` when the GPU went away under it, where `vello_gpu` and egui panic, and
    /// the panic when it was something else. Either way it was in the middle of their work:
    /// nothing they hold may be used again.
    pub fn draw<R>(&self, draw: impl FnOnce() -> R) -> Result<Option<R>, Panic> {
        match guarded("the drawing", draw) {
            Ok(drawn) => Ok(Some(drawn)),
            Err(_) if self.is_lost() => Ok(None),
            Err(panic) => Err(panic),
        }
    }

    /// For example `Metal Apple M3 Pro`.
    pub fn describe(&self) -> String {
        let info = self.adapter.get_info();
        format!("{:?} {}", info.backend, info.name)
    }
}
