// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Vulkan adapter selection and the device.

use std::sync::Arc;

use winit::window::Window;

/// Error while setting up rendering.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// No Vulkan adapter is available (no driver or no Vulkan support).
    #[error("no Vulkan GPU found; install a Vulkan driver for your graphics card")]
    NoAdapter,
    /// The window surface could not be created.
    #[error("cannot create a Vulkan surface for the window: {0}")]
    Surface(#[from] wgpu::CreateSurfaceError),
    /// The device could not be created.
    #[error("cannot open the GPU: {0}")]
    Device(#[from] wgpu::RequestDeviceError),
    /// An image could not be decoded.
    #[error("cannot decode image: {0}")]
    Image(#[from] image::ImageError),
}

/// Description of one Vulkan adapter, for the launcher's GPU list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuInfo {
    /// Adapter name, as used in the settings.
    pub name: String,
    /// Discrete, integrated, virtual, CPU or other.
    pub kind: String,
    /// Driver name and version.
    pub driver: String,
}

/// Options for opening the GPU.
#[derive(Debug, Clone, Default)]
pub struct GpuOptions {
    /// Preferred adapter name (from the settings); `None` = automatic.
    pub preferred_gpu: Option<String>,
    /// Also enable the Vulkan validation layers.
    pub vulkan_validation: bool,
}

/// What the graphics card is asked through: Vulkan; on Apple's systems, which have none, their own Metal.
const BACKEND: wgpu::Backends = if cfg!(target_vendor = "apple") {
    wgpu::Backends::METAL
} else {
    wgpu::Backends::VULKAN
};

/// Creates an instance of [`BACKEND`] only; `window` provides the display handle that
/// surfaces need on Wayland.
fn instance(validation: bool, window: Option<Arc<Window>>) -> wgpu::Instance {
    let mut flags = wgpu::InstanceFlags::from_build_config();
    if validation {
        flags |= wgpu::InstanceFlags::VALIDATION | wgpu::InstanceFlags::DEBUG;
    }
    let mut descriptor = match window {
        Some(window) => wgpu::InstanceDescriptor::new_with_display_handle(Box::new(window)),
        None => wgpu::InstanceDescriptor::new_without_display_handle(),
    };
    descriptor.backends = BACKEND;
    descriptor.flags = flags;
    wgpu::Instance::new(descriptor)
}

/// Lists the Vulkan adapters of this machine, best first.
pub fn list_gpus() -> Vec<GpuInfo> {
    let instance = instance(false, None);
    let mut adapters = pollster::block_on(instance.enumerate_adapters(BACKEND));
    adapters.sort_by_key(|a| rank(&a.get_info()));
    adapters
        .iter()
        .map(|a| {
            let info = a.get_info();
            GpuInfo {
                name: info.name.clone(),
                kind: format!("{:?}", info.device_type),
                driver: format!("{} {}", info.driver, info.driver_info)
                    .trim()
                    .to_owned(),
            }
        })
        .collect()
}

/// Lower is better: discrete, integrated, virtual, other, CPU.
fn rank(info: &wgpu::AdapterInfo) -> u8 {
    match info.device_type {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::VirtualGpu => 2,
        wgpu::DeviceType::Other => 3,
        wgpu::DeviceType::Cpu => 4,
    }
}

/// The opened GPU: instance, adapter, device and queue.
pub struct GpuContext {
    /// The wgpu instance (Vulkan only).
    pub instance: wgpu::Instance,
    /// The chosen adapter.
    pub adapter: wgpu::Adapter,
    /// The logical device.
    pub device: wgpu::Device,
    /// The queue.
    pub queue: wgpu::Queue,
    /// The textures of files that are on the card.
    pub textures: crate::SharedTextures,
}

impl std::fmt::Debug for GpuContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuContext")
            .field("adapter", &self.adapter.get_info().name)
            .finish_non_exhaustive()
    }
}

/// The card's memory is taken in blocks of this size
/// (`docs/adr/0023-texture-pipeline.md` §2, measured).
const MEMORY_BLOCK: u64 = 32 << 20;

impl GpuContext {
    /// What this program holds in the card's memory, by name, largest first
    /// (measurements): files are one entry, everything else one per label.
    pub fn memory_report(&self) -> String {
        use std::fmt::Write;
        let Some(report) = self.device.generate_allocator_report() else {
            return "no report".to_owned();
        };
        let mib = |b: u64| b as f64 / f64::from(1 << 20);
        let mut parts: std::collections::BTreeMap<&str, (usize, u64)> = Default::default();
        for a in &report.allocations {
            let name = if a.name.contains(".png") {
                "files"
            } else {
                a.name.as_str()
            };
            let part = parts.entry(name).or_default();
            part.0 += 1;
            part.1 += a.size;
        }
        let mut parts: Vec<_> = parts.into_iter().collect();
        parts.sort_by_key(|(_, (_, bytes))| std::cmp::Reverse(*bytes));
        let mut out = format!(
            "{:.0} MiB used of {:.0} reserved in {} blocks:",
            mib(report.total_allocated_bytes),
            mib(report.total_reserved_bytes),
            report.blocks.len()
        );
        for (name, (count, bytes)) in parts.into_iter().take(24) {
            let _ = write!(out, " {name} x{count} {:.1};", mib(bytes));
        }
        out
    }

    /// Opens the GPU for `window` and returns the context with the window's
    /// surface. The adapter is the preferred one if it can present to the
    /// window, otherwise the best one that can.
    pub fn new(
        window: Arc<Window>,
        options: &GpuOptions,
    ) -> Result<(Self, wgpu::Surface<'static>), RenderError> {
        let instance = instance(options.vulkan_validation, Some(Arc::clone(&window)));
        let surface = instance.create_surface(window)?;
        let mut adapters: Vec<wgpu::Adapter> =
            pollster::block_on(instance.enumerate_adapters(BACKEND))
                .into_iter()
                .filter(|a| a.is_surface_supported(&surface))
                .collect();
        adapters.sort_by_key(|a| rank(&a.get_info()));
        let preferred = options
            .preferred_gpu
            .as_deref()
            .and_then(|name| adapters.iter().position(|a| a.get_info().name == name));
        if options.preferred_gpu.is_some() && preferred.is_none() {
            tracing::warn!(
                "preferred GPU {:?} not available; choosing automatically",
                options.preferred_gpu
            );
        }
        let index = preferred.unwrap_or(0);
        if index >= adapters.len() {
            return Err(RenderError::NoAdapter);
        }
        let adapter = adapters.swap_remove(index);
        let info = adapter.get_info();
        tracing::info!(
            "GPU: {} ({:?}, {} {})",
            info.name,
            info.device_type,
            info.driver,
            info.driver_info
        );
        let (device, queue) = open_device(&adapter)?;
        Ok((
            Self {
                instance,
                adapter,
                device,
                queue,
                textures: crate::SharedTextures::default(),
            },
            surface,
        ))
    }

    /// Opens the best Vulkan adapter without a window (offscreen rendering:
    /// tests and render checks).
    pub fn headless() -> Result<Self, RenderError> {
        let instance = instance(false, None);
        let mut adapters = pollster::block_on(instance.enumerate_adapters(BACKEND));
        adapters.sort_by_key(|a| rank(&a.get_info()));
        if adapters.is_empty() {
            return Err(RenderError::NoAdapter);
        }
        let adapter = adapters.swap_remove(0);
        let (device, queue) = open_device(&adapter)?;
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            textures: crate::SharedTextures::default(),
        })
    }

    /// True when the device samples BC-compressed textures
    /// (`docs/adr/0023-texture-pipeline.md`).
    pub fn supports_bc(&self) -> bool {
        self.device
            .features()
            .contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
    }
}

/// The device with the optional features Abyssal uses when the adapter
/// has them (BC texture formats; time marks while they are measured).
fn open_device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue), RenderError> {
    let mut optional = wgpu::Features::TEXTURE_COMPRESSION_BC;
    if tracing::enabled!(target: "abyssal::gpu_times", tracing::Level::DEBUG) {
        optional |= crate::gpu_times::FEATURES;
    }
    Ok(pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("Abyssal device"),
            required_features: adapter.features() & optional,
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            // The default takes 128 to 256 MiB at once: at an outpost 390 MiB
            // stood empty.
            memory_hints: wgpu::MemoryHints::Manual {
                suballocated_device_memory_block_size: MEMORY_BLOCK..MEMORY_BLOCK,
            },
            ..wgpu::DeviceDescriptor::default()
        },
    ))?)
}
