// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The render thread: owns the GPU and draws the newest GUI draw list
//! (`docs/adr/0005-client-threads-and-ui-draw-lists.md`).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use abyssal_render::world::{WorldFrame, WorldRenderer};
use abyssal_render::{GpuContext, GpuOptions, WindowSurface, wgpu};
use abyssal_ui::{UiDrawList, UiRenderer};
use crossbeam_channel::{Receiver, TryRecvError};
use winit::event_loop::EventLoopProxy;
use winit::window::Window;

use super::UserEvent;

/// One frame for the render thread: the world (if any) and the GUI on top.
#[derive(Debug, Clone, Default)]
pub struct Frame {
    /// The GUI draw list.
    pub ui: UiDrawList,
    /// The world view, drawn first.
    pub world: Option<WorldFrame>,
    /// A loading-screen frame: not counted for `--screenshot`
    /// (`loading-screen.md` §13).
    pub loading: bool,
}

/// Messages from the main thread.
#[derive(Debug)]
pub enum RenderMsg {
    /// The window's drawable size changed.
    Resized(u32, u32),
    /// Vertical sync and the frame limit changed (settings applied).
    Pacing {
        /// Vertical sync.
        vsync: bool,
        /// Frame limit without vsync (0 = unlimited).
        frame_limit: u32,
    },
}

/// Settings the render thread needs.
pub struct RenderSetup {
    pub window: Arc<Window>,
    pub options: GpuOptions,
    pub vsync: bool,
    /// Frames per second when vsync is off (0 = unlimited).
    pub frame_limit: u32,
    /// Save the first complete frames to this PNG and quit.
    pub screenshot: Option<PathBuf>,
    /// Frames drawn before the screenshot.
    pub screenshot_frame: u32,
}

/// Runs until the main thread drops its sender. Reports errors and the
/// screenshot exit through `proxy`.
pub fn run(
    setup: RenderSetup,
    frames: triple_buffer::Output<Frame>,
    messages: Receiver<RenderMsg>,
    proxy: EventLoopProxy<UserEvent>,
) {
    // A panic (e.g. a GPU validation error) must close the window too,
    // or the main thread would wait forever.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        render_loop(setup, frames, messages, &proxy)
    }))
    .unwrap_or_else(|_| Err(anyhow::anyhow!("the render thread panicked")));
    let _ = proxy.send_event(UserEvent::Exit(result.err().map(|e| format!("{e:#}"))));
}

fn render_loop(
    mut setup: RenderSetup,
    mut frames: triple_buffer::Output<Frame>,
    messages: Receiver<RenderMsg>,
    proxy: &EventLoopProxy<UserEvent>,
) -> anyhow::Result<()> {
    let (gpu, surface) = GpuContext::new(Arc::clone(&setup.window), &setup.options)?;
    let mut surface = WindowSurface::new(
        &gpu,
        Arc::clone(&setup.window),
        surface,
        setup.vsync,
        setup.screenshot.is_some(),
    );
    let mut ui = UiRenderer::new(&gpu, surface.format())?;
    let mut world: Option<WorldRenderer> = None;
    let mut drawn = 0_u32;
    let mut last_frame = Instant::now();
    let mut counted = (0_u32, Instant::now());
    loop {
        loop {
            match messages.try_recv() {
                Ok(RenderMsg::Resized(w, h)) => surface.resize(&gpu, w, h),
                Ok(RenderMsg::Pacing { vsync, frame_limit }) => {
                    if vsync != setup.vsync {
                        surface.set_vsync(&gpu, vsync);
                    }
                    setup.vsync = vsync;
                    setup.frame_limit = frame_limit;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        frames.update();
        let frame_data = frames.output_buffer();
        let list = &frame_data.ui;
        let (width, height) = surface.size();
        if list.screen != (width, height) {
            // The GUI has not caught up with a resize yet; keep the old frame.
            std::thread::sleep(Duration::from_millis(2));
            continue;
        }
        ui.prepare(&gpu, list);
        let clear = list.clear;
        let Some(frame) = surface.acquire(&gpu) else {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        if let Some(w) = &frame_data.world {
            let renderer = world.get_or_insert_with(|| WorldRenderer::new(&gpu, surface.format()));
            renderer.render(&gpu, &mut encoder, w, &view, (width, height));
        }
        let load = if frame_data.world.is_some() {
            wgpu::LoadOp::Load
        } else {
            wgpu::LoadOp::Clear(wgpu::Color {
                r: f64::from(clear[0]),
                g: f64::from(clear[1]),
                b: f64::from(clear[2]),
                a: f64::from(clear[3]),
            })
        };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("gui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            ui.draw(&gpu, &mut pass, (width, height));
        }
        gpu.queue.submit([encoder.finish()]);
        if (!list.cmds.is_empty() || frame_data.world.is_some()) && !frame_data.loading {
            drawn += 1;
        }
        // Some frames first, so textures are uploaded and scripted input ran.
        if let Some(path) = setup
            .screenshot
            .as_ref()
            .filter(|_| drawn == setup.screenshot_frame)
        {
            let rgba = abyssal_render::read_rgba(&gpu, &frame.texture)?;
            image::save_buffer(path, &rgba, width, height, image::ExtendedColorType::Rgba8)?;
            tracing::info!("screenshot saved to {}", path.display());
            let _ = proxy.send_event(UserEvent::Exit(None));
        }
        setup.window.pre_present_notify();
        gpu.queue.present(frame);
        if !setup.vsync && setup.frame_limit > 0 {
            let frame_time = Duration::from_secs_f64(1.0 / f64::from(setup.frame_limit));
            if let Some(rest) = frame_time.checked_sub(last_frame.elapsed()) {
                std::thread::sleep(rest);
            }
        }
        last_frame = Instant::now();
        counted.0 += 1;
        let elapsed = counted.1.elapsed().as_secs_f64();
        if elapsed >= 5.0 {
            tracing::debug!("render: {:.0} frames/s", f64::from(counted.0) / elapsed);
            counted = (0, Instant::now());
        }
    }
}
