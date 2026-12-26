// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The launcher window: winit + egui on the wgpu (Vulkan) renderer.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use abyssal_render::{GpuContext, GpuOptions, WindowSurface, wgpu};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

use crate::LauncherError;
use crate::app::LauncherState;

/// Options for [`run`].
#[derive(Debug, Clone, Default)]
pub struct LaunchOptions {
    /// Save a frame of this tab to a PNG and quit (for checks and docs).
    pub screenshot: Option<(PathBuf, crate::app::Tab)>,
}

/// Opens the launcher and runs it until it is closed. `exe` is the Abyssal
/// executable used to start the game.
pub fn run(
    settings_path: &Path,
    exe: PathBuf,
    options: LaunchOptions,
) -> Result<(), LauncherError> {
    let event_loop = EventLoop::new().map_err(|e| LauncherError::Window(e.to_string()))?;
    let mut app = App {
        state: LauncherState::new(settings_path, exe),
        view: None,
        error: None,
        screenshot: options.screenshot,
        frames: 0,
        next_draw: None,
    };
    if let Some((_, tab)) = &app.screenshot {
        app.state.tab = *tab;
    }
    event_loop
        .run_app(&mut app)
        .map_err(|e| LauncherError::Window(e.to_string()))?;
    app.state.save();
    app.error.map_or(Ok(()), Err)
}

struct View {
    gpu: GpuContext,
    surface: WindowSurface,
    egui: egui::Context,
    input: egui_winit::State,
    renderer: egui_wgpu::Renderer,
}

struct App {
    state: LauncherState,
    view: Option<View>,
    error: Option<LauncherError>,
    screenshot: Option<(PathBuf, crate::app::Tab)>,
    frames: u32,
    /// When egui wants the next frame, if nothing happens before.
    next_draw: Option<Instant>,
}

impl App {
    fn create(&mut self, event_loop: &ActiveEventLoop) -> Result<(), LauncherError> {
        // Size the launcher relative to the monitor: about 60 % × 65 % of the
        // screen, within sensible limits (logical pixels).
        let monitor = event_loop
            .primary_monitor()
            .or_else(|| event_loop.available_monitors().next());
        if let Some(m) = &monitor {
            self.state.monitor_size = Some((m.size().width, m.size().height));
        }
        self.state.monitors = event_loop
            .available_monitors()
            .map(|m| {
                let size = (m.size().width, m.size().height);
                let mut resolutions: Vec<(u32, u32)> = m
                    .video_modes()
                    .filter(|v| {
                        v.bit_depth() >= 24 && v.size().width >= 1024 && v.size().height >= 540
                    })
                    .map(|v| (v.size().width, v.size().height))
                    .collect();
                resolutions.sort_unstable();
                resolutions.dedup();
                if !resolutions.contains(&size) {
                    resolutions.push(size);
                }
                crate::app::MonitorInfo {
                    name: m.name().unwrap_or_default(),
                    size,
                    resolutions,
                }
            })
            .collect();
        let (logical_w, logical_h) = monitor.map_or((1280.0, 720.0), |m| {
            let scale = m.scale_factor();
            (
                f64::from(m.size().width) / scale,
                f64::from(m.size().height) / scale,
            )
        });
        let width = (logical_w * 0.6).clamp(900.0, 1500.0).min(logical_w);
        let height = (logical_h * 0.65).clamp(620.0, 1000.0).min(logical_h);
        let attributes = Window::default_attributes()
            .with_title("Abyssal")
            .with_window_icon(crate::icon::window_icon())
            .with_inner_size(winit::dpi::LogicalSize::new(width, height))
            .with_min_inner_size(winit::dpi::LogicalSize::new(760.0, 520.0));
        let window = Arc::new(
            event_loop
                .create_window(crate::icon::named(attributes))
                .map_err(|e| LauncherError::Window(e.to_string()))?,
        );
        // The launcher always picks the GPU automatically, so a bad GPU setting
        // can be fixed from here.
        let (gpu, surface) = GpuContext::new(Arc::clone(&window), &GpuOptions::default())?;
        let surface = WindowSurface::new(
            &gpu,
            Arc::clone(&window),
            surface,
            true,
            2,
            self.screenshot.is_some(),
        );
        let egui = egui::Context::default();
        crate::theme::apply(&egui);
        crate::theme::install_fonts(
            &egui,
            self.state.install.as_ref().ok().map(|i| i.root.as_path()),
        );
        let input = egui_winit::State::new(
            egui.clone(),
            egui::ViewportId::ROOT,
            &*window,
            Some(window.scale_factor() as f32),
            None,
            Some(gpu.device.limits().max_texture_dimension_2d as usize),
        );
        let renderer = egui_wgpu::Renderer::new(
            &gpu.device,
            surface.format(),
            egui_wgpu::RendererOptions::default(),
        );
        self.view = Some(View {
            gpu,
            surface,
            egui,
            input,
            renderer,
        });
        Ok(())
    }

    fn redraw(&mut self) {
        let Some(view) = self.view.as_mut() else {
            return;
        };
        let window = Arc::clone(view.surface.window());
        let raw = view.input.take_egui_input(&window);
        let state = &mut self.state;
        let mut output = view.egui.run_ui(raw, |ui| crate::ui::draw(ui, state));
        view.input
            .handle_platform_output(&window, output.platform_output);
        self.next_draw = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .and_then(|v| Instant::now().checked_add(v.repaint_delay));
        let primitives = view.egui.tessellate(output.shapes, output.pixels_per_point);
        for (id, deltas) in &output.textures_delta.set {
            for delta in deltas {
                view.renderer
                    .update_texture(&view.gpu.device, &view.gpu.queue, *id, delta);
            }
        }
        let (width, height) = view.surface.size();
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [width, height],
            pixels_per_point: output.pixels_per_point,
        };
        if let Some(frame) = view.surface.acquire(&view.gpu) {
            let target = frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            let mut encoder =
                view.gpu
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("launcher"),
                    });
            let extra = view.renderer.update_buffers(
                &view.gpu.device,
                &view.gpu.queue,
                &mut encoder,
                &primitives,
                &screen,
            );
            {
                let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0.50,
                                g: 0.58,
                                b: 0.47,
                                a: 1.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                let mut pass = pass.forget_lifetime();
                view.renderer.render(&mut pass, &primitives, &screen);
            }
            view.gpu
                .queue
                .submit(extra.into_iter().chain([encoder.finish()]));
            self.frames += 1;
            // Wait for background work and a few frames so the layout settles.
            if let Some((path, _)) = &self.screenshot
                && !self.state.busy()
                && self.frames >= 5
            {
                match abyssal_render::read_rgba(&view.gpu, &frame.texture) {
                    Ok(rgba) => {
                        if let Err(e) = image::save_buffer(
                            path,
                            &rgba,
                            width,
                            height,
                            image::ExtendedColorType::Rgba8,
                        ) {
                            tracing::error!("{e}");
                        }
                    }
                    Err(e) => tracing::error!("{e}"),
                }
                self.state.quit = true;
            }
            window.pre_present_notify();
            view.gpu.queue.present(frame);
        }
        for id in &output.textures_delta.free {
            view.renderer.free_texture(id);
        }
        // Applied above; egui checks in debug builds that none is lost.
        output.textures_delta.clear();
        if self.state.busy() || self.screenshot.is_some() {
            window.request_redraw();
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.view.is_none()
            && let Err(e) = self.create(event_loop)
        {
            self.error = Some(e);
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(view) = self.view.as_mut() else {
            return;
        };
        let response = view.input.on_window_event(view.surface.window(), &event);
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => view.surface.resize(&view.gpu, size.width, size.height),
            WindowEvent::RedrawRequested => {
                self.redraw();
                if self.state.quit {
                    event_loop.exit();
                }
                return;
            }
            _ => {}
        }
        if response.repaint {
            view.surface.window().request_redraw();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let due = self.next_draw.is_some_and(|at| at <= Instant::now());
        if let Some(view) = self.view.as_ref().filter(|_| due) {
            self.next_draw = None;
            view.surface.window().request_redraw();
        }
        event_loop.set_control_flow(match self.next_draw {
            Some(at) => ControlFlow::WaitUntil(at),
            None => ControlFlow::Wait,
        });
    }
}
