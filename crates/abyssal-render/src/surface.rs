// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A window's swapchain.

use std::sync::Arc;

use winit::window::Window;

use crate::GpuContext;

/// The surface of one window and its configuration.
pub struct WindowSurface {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
}

impl std::fmt::Debug for WindowSurface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowSurface")
            .field("size", &(self.config.width, self.config.height))
            .field("format", &self.config.format)
            .finish_non_exhaustive()
    }
}

impl WindowSurface {
    /// Configures `surface` for `window`. With `vsync`, presentation waits
    /// for vertical blank (FIFO); without, it uses mailbox or immediate mode
    /// when the GPU offers one. `frames_in_flight` (1 to 3) is how many
    /// frames may wait for the screen: fewer react sooner, more keep the
    /// graphics card busy. With `capture`, frames can be read back
    /// (screenshots) if the surface allows it.
    pub fn new(
        gpu: &GpuContext,
        window: Arc<Window>,
        surface: wgpu::Surface<'static>,
        vsync: bool,
        frames_in_flight: u32,
        capture: bool,
    ) -> Self {
        let size = window.inner_size();
        let caps = surface.get_capabilities(&gpu.adapter);
        // 8-bit non-sRGB target, like the original's back buffer: blending
        // happens in gamma space.
        let format = [
            wgpu::TextureFormat::Bgra8Unorm,
            wgpu::TextureFormat::Rgba8Unorm,
        ]
        .into_iter()
        .find(|f| caps.formats.contains(f))
        .or_else(|| caps.formats.iter().copied().find(|f| !f.is_srgb()))
        .unwrap_or(caps.formats[0]);
        let present_mode = present_mode(&caps, vsync);
        let config = wgpu::SurfaceConfiguration {
            usage: if capture && caps.usages.contains(wgpu::TextureUsages::COPY_SRC) {
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC
            } else {
                wgpu::TextureUsages::RENDER_ATTACHMENT
            },
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            desired_maximum_frame_latency: frames_in_flight.clamp(1, 3),
            alpha_mode: caps.alpha_modes[0],
            view_formats: Vec::new(),
            color_space: wgpu::SurfaceColorSpace::default(),
        };
        surface.configure(&gpu.device, &config);
        Self {
            window,
            surface,
            config,
        }
    }

    /// The window.
    pub fn window(&self) -> &Arc<Window> {
        &self.window
    }

    /// The swapchain format.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.config.format
    }

    /// Current size in pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Switches vertical sync on or off.
    pub fn set_vsync(&mut self, gpu: &GpuContext, vsync: bool) {
        let caps = self.surface.get_capabilities(&gpu.adapter);
        self.config.present_mode = present_mode(&caps, vsync);
        self.surface.configure(&gpu.device, &self.config);
    }

    /// Reconfigures after the window was resized.
    pub fn resize(&mut self, gpu: &GpuContext, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&gpu.device, &self.config);
    }

    /// Acquires the next image to draw into, or `None` to skip this frame
    /// (minimized window, timeout, or a surface that had to be reconfigured).
    pub fn acquire(&mut self, gpu: &GpuContext) -> Option<wgpu::SurfaceTexture> {
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => Some(frame),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                self.surface.configure(&gpu.device, &self.config);
                Some(frame)
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&gpu.device, &self.config);
                None
            }
            other => {
                tracing::debug!("skipping frame: {other:?}");
                None
            }
        }
    }
}

/// FIFO with vsync; otherwise mailbox or immediate when offered.
fn present_mode(caps: &wgpu::SurfaceCapabilities, vsync: bool) -> wgpu::PresentMode {
    if vsync {
        wgpu::PresentMode::Fifo
    } else if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
        wgpu::PresentMode::Mailbox
    } else if caps.present_modes.contains(&wgpu::PresentMode::Immediate) {
        wgpu::PresentMode::Immediate
    } else {
        wgpu::PresentMode::Fifo
    }
}
