// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The render thread: owns the GPU and draws the newest GUI draw list
//! (`docs/adr/0005-client-threads-and-ui-draw-lists.md`).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use abyssal_render::world::{
    AntiAliasing, ImageQuality, TextureOptions, WorldFrame, WorldRenderer,
};
use abyssal_render::{GpuContext, GpuOptions, WindowSurface, wgpu};
use abyssal_ui::{UiDrawList, UiRenderer};
use crossbeam_channel::{Receiver, TryRecvError};
use winit::event_loop::EventLoopProxy;
use winit::window::Window;

use super::UserEvent;
use super::frames::FrameOut;

/// Without a frame limit an unchanged frame is drawn again only after this.
const IDLE_REDRAW: Duration = Duration::from_millis(50);
/// While it waits for a frame the renderer looks this often for messages of
/// the main thread.
const MESSAGES: Duration = Duration::from_millis(5);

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
    /// Videos whose pictures the GUI may draw (`TextureKey::Video`); a
    /// video missing from the list is released (ADR 0022).
    pub videos: Vec<Arc<abyssal_video::VideoSource>>,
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
    /// The `compresstextures` setting changed: textures loaded from now
    /// on follow it, loaded ones stay (`docs/adr/0023-texture-pipeline.md`).
    ///
    /// Mipmaps on or off concerns loaded textures too: the world renderer
    /// is made anew (`docs/adr/0026-anti-aliasing-and-mipmaps.md`).
    Textures {
        /// The `compresstextures` setting.
        compress: bool,
        /// The mipmaps setting.
        mipmaps: bool,
    },
    /// Anti-aliasing and the size of the world image changed.
    Quality(ImageQuality),
}

/// The image quality the settings ask for.
pub fn image_quality(g: &abyssal_config::GraphicsSettings) -> ImageQuality {
    ImageQuality {
        anti_aliasing: match g.anti_aliasing {
            abyssal_config::AntiAliasing::Off => AntiAliasing::Off,
            abyssal_config::AntiAliasing::Fxaa => AntiAliasing::Fxaa,
            abyssal_config::AntiAliasing::Smaa => AntiAliasing::Smaa,
        },
        supersampling: g.world_resolution.factor(),
    }
}

/// Settings the render thread needs.
pub struct RenderSetup {
    pub window: Arc<Window>,
    pub options: GpuOptions,
    pub vsync: bool,
    /// Frames per second when vsync is off (0 = unlimited).
    pub frame_limit: u32,
    /// Frames that may wait for the screen.
    pub frames_in_flight: u32,
    /// Save the first complete frames to this PNG and quit.
    pub screenshot: Option<PathBuf>,
    /// Frames drawn before the screenshot.
    pub screenshot_frame: u32,
    /// The `compresstextures` setting (BC7 through Abyssal's cache).
    pub compress_textures: bool,
    /// Smaller copies of the world's textures.
    pub mipmaps: bool,
    /// Anti-aliasing and the size of the world image.
    pub quality: ImageQuality,
}

/// Abyssal's BC7 texture cache folder (`docs/adr/0023-texture-pipeline.md`):
/// in the user's cache folder, never in the install.
fn texture_cache_dir() -> Option<PathBuf> {
    dirs::cache_dir().map(|d| d.join("abyssal").join("textures"))
}

/// Runs until the main thread drops its sender. Reports errors and the
/// screenshot exit through `proxy`.
pub fn run(
    setup: RenderSetup,
    frames: FrameOut,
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
    mut frames: FrameOut,
    messages: Receiver<RenderMsg>,
    proxy: &EventLoopProxy<UserEvent>,
) -> anyhow::Result<()> {
    let started = Instant::now();
    let (gpu, surface) = GpuContext::new(Arc::clone(&setup.window), &setup.options)?;
    let gpu_ready = started.elapsed();
    let mut surface = WindowSurface::new(
        &gpu,
        Arc::clone(&setup.window),
        surface,
        setup.vsync,
        setup.frames_in_flight,
        setup.screenshot.is_some(),
    );
    let mut ui = UiRenderer::new(&gpu, surface.format())?;
    tracing::info!(
        "render thread: GPU opened in {:.0} ms, GUI renderer created in {:.0} ms",
        gpu_ready.as_secs_f64() * 1000.0,
        (started.elapsed() - gpu_ready).as_secs_f64() * 1000.0
    );
    let mut world: Option<WorldRenderer> = None;
    let mut textures = texture_options(&gpu, setup.compress_textures, setup.mipmaps);
    ui.set_texture_loader(textures.loader.clone());
    let mut drawn = 0_u32;
    let mut last_frame = Instant::now();
    let mut counted = (0_u32, Instant::now());
    let mut stats = FrameStats::default();
    let mut waits = Waits::default();
    let check = std::env::var_os("ABYSSAL_RENDER_CHECK").is_some();
    let mut previous_ui: Option<UiDrawList> = None;
    let mut videos = super::video::RenderVideos::default();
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
                Ok(RenderMsg::Quality(quality)) => {
                    setup.quality = quality;
                    if let Some(w) = &mut world {
                        w.set_quality(quality);
                    }
                }
                Ok(RenderMsg::Textures { compress, mipmaps }) => {
                    let loader = &mut textures.loader;
                    loader.set_compress(compress, &gpu, texture_cache_dir());
                    ui.set_texture_loader(loader.clone());
                    if mipmaps != setup.mipmaps {
                        setup.mipmaps = mipmaps;
                        *loader = loader.clone().with_mipmaps(mipmaps);
                        world = None;
                    }
                    if let Some(w) = &mut world {
                        w.set_texture_loader(textures.loader.clone());
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        // The hitch detector's frame (`abyssal_core::hitch`); the frame
        // limit's sleep below is outside it.
        let budget_us = if !setup.vsync && setup.frame_limit > 0 {
            1_000_000 / u64::from(setup.frame_limit)
        } else {
            16_667
        };
        let hitch_frame = tracing::trace_span!(
            target: "abyssal::hitch",
            "frame",
            thread = "render",
            budget_us
        )
        .entered();
        let fresh = frames.update();
        // Without a limit nobody waits: only frames that show something new
        // are drawn, except now and then for a window that wants one.
        let unlimited = !setup.vsync && setup.frame_limit == 0;
        if unlimited
            && !fresh
            && let Some(rest) = IDLE_REDRAW.checked_sub(last_frame.elapsed())
        {
            drop(hitch_frame);
            let started = Instant::now();
            frames.wait_made(rest.min(MESSAGES));
            waits.frame += started.elapsed();
            continue;
        }
        let frame_data = frames.frame();
        let list = &frame_data.ui;
        let (width, height) = surface.size();
        if list.screen != (width, height) {
            // The GUI has not caught up with a resize yet; keep the old frame.
            std::thread::sleep(Duration::from_millis(2));
            continue;
        }
        videos.update(&gpu, &mut ui, &frame_data.videos);
        {
            let _hitch = tracing::trace_span!(target: "abyssal::hitch", "gui_prepare").entered();
            ui.prepare(&gpu, list);
        }
        let clear = list.clear;
        let acquired = {
            let _hitch = tracing::trace_span!(target: "abyssal::hitch", "acquire").entered();
            let started = Instant::now();
            let acquired = surface.acquire(&gpu);
            waits.image += started.elapsed();
            acquired
        };
        let Some(frame) = acquired else {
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
            let renderer = world.get_or_insert_with(|| {
                let _hitch = tracing::trace_span!(target: "abyssal::hitch", "pipelines").entered();
                let started = Instant::now();
                let mut renderer =
                    WorldRenderer::with_textures(&gpu, surface.format(), textures.clone());
                renderer.set_quality(setup.quality);
                tracing::info!(
                    "world renderer (pipelines) created in {:.0} ms",
                    started.elapsed().as_secs_f64() * 1000.0
                );
                renderer
            });
            let recording = Instant::now();
            let _hitch = tracing::trace_span!(target: "abyssal::hitch", "world_record").entered();
            renderer.render(&gpu, &mut encoder, w, &view, (width, height));
            stats.recorded(recording.elapsed());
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
        if frame_data.world.is_some() && !frame_data.loading {
            stats.world_frame();
        }
        if drawn == 1 && !stats.first_frame {
            stats.first_frame = true;
            tracing::info!("first frame drawn");
        }
        // Some frames first, so textures are uploaded and scripted input ran.
        if let Some(path) = setup
            .screenshot
            .as_ref()
            .filter(|_| drawn == setup.screenshot_frame)
        {
            let memory = world
                .as_ref()
                .map(WorldRenderer::texture_memory)
                .unwrap_or_default();
            stats.report(memory, ui.texture_memory());
            tracing::debug!(target: "abyssal::gpu_memory", "{}", gpu.memory_report());
            if let Some(previous) = previous_ui.as_ref().filter(|_| check) {
                gui_check(previous, list);
            }
            if let Some(w) = &frame_data.world {
                render_check(&gpu, surface.format(), &textures, w, (width, height));
            }
            let rgba = abyssal_render::read_rgba(&gpu, &frame.texture)?;
            image::save_buffer(path, &rgba, width, height, image::ExtendedColorType::Rgba8)?;
            tracing::info!("screenshot saved to {}", path.display());
            let _ = proxy.send_event(UserEvent::Exit(None));
        }
        if check && drawn + 1 == setup.screenshot_frame {
            previous_ui = Some(list.clone());
        }
        setup.window.pre_present_notify();
        {
            let _hitch = tracing::trace_span!(target: "abyssal::hitch", "present").entered();
            let started = Instant::now();
            gpu.queue.present(frame);
            waits.present += started.elapsed();
        }
        drop(hitch_frame);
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
            let each = |d: Duration| d.as_secs_f64() * 1000.0 / f64::from(counted.0);
            tracing::debug!(
                "render: {:.0} frames/s (ms each: {:.2} for a frame, {:.2} for an image, \
                 {:.2} to show it)",
                f64::from(counted.0) / elapsed,
                each(waits.frame),
                each(waits.image),
                each(waits.present)
            );
            counted = (0, Instant::now());
            waits = Waits::default();
        }
    }
}

/// How the world renderer loads textures. `ABYSSAL_TEXTURES=reference`
/// selects the pipeline before ADR 0023 (all scene textures at once, RGBA8)
/// for measurements and render checks.
fn texture_options(gpu: &GpuContext, compress: bool, mipmaps: bool) -> TextureOptions {
    if std::env::var("ABYSSAL_TEXTURES").is_ok_and(|v| v == "reference") {
        tracing::info!("textures: reference pipeline (ABYSSAL_TEXTURES=reference)");
        return TextureOptions::reference();
    }
    TextureOptions {
        loader: abyssal_render::TextureLoader::new(gpu, compress, texture_cache_dir())
            .with_mipmaps(mipmaps),
        ..TextureOptions::default()
    }
}

/// `ABYSSAL_RENDER_CHECK=1` with `--screenshot`: draws the screenshot's
/// world frame offscreen with fresh renderers (the pipeline before ADR
/// 0023, the current one without compression, the current one) and logs
/// how they differ (`docs/adr/0023-texture-pipeline.md` §6).
fn render_check(
    gpu: &GpuContext,
    format: wgpu::TextureFormat,
    current: &TextureOptions,
    frame: &WorldFrame,
    size: (u32, u32),
) {
    use abyssal_render::world::{ImageDiff, render_offscreen};
    if std::env::var_os("ABYSSAL_RENDER_CHECK").is_none() {
        return;
    }
    if let Some(folder) = std::env::var_os("ABYSSAL_SHOTS").map(PathBuf::from) {
        // Only this one: with the uncompressed textures of the check below
        // as well, 4 GB of graphics memory do not suffice.
        quality_check(gpu, format, current, frame, size, &folder);
        return;
    }
    let draw = |options: TextureOptions| render_offscreen(gpu, format, options, frame, size);
    let uncompressed = TextureOptions {
        loader: abyssal_render::TextureLoader::uncompressed(),
        ..current.clone()
    };
    match (
        draw(TextureOptions::reference()),
        draw(uncompressed),
        draw(current.clone()),
    ) {
        (Ok(reference), Ok(lazy), Ok(now)) => {
            tracing::info!(
                "render check: current pipeline without compression vs reference: {}",
                ImageDiff::of(&reference, &lazy)
            );
            tracing::info!(
                "render check: current pipeline (compression {}) vs reference: {}",
                if current.loader.compresses() {
                    "on"
                } else {
                    "off"
                },
                ImageDiff::of(&reference, &now)
            );
        }
        (a, b, c) => tracing::warn!("render check failed: {:?}", [a.err(), b.err(), c.err()]),
    }
}

/// With `ABYSSAL_SHOTS=<folder>` too: the frame with every image quality
/// setting as a picture, and what each costs
/// (`docs/adr/0026-anti-aliasing-and-mipmaps.md`).
fn quality_check(
    gpu: &GpuContext,
    format: wgpu::TextureFormat,
    current: &TextureOptions,
    frame: &WorldFrame,
    size: (u32, u32),
    folder: &std::path::Path,
) {
    use abyssal_render::world::time_offscreen;
    /// Frames until every texture is loaded, and frames measured.
    const COUNTS: (usize, usize) = (80, 80);
    for (name, anti_aliasing, supersampling, mipmaps) in [
        ("off", AntiAliasing::Off, 1.0, false),
        ("fxaa", AntiAliasing::Fxaa, 1.0, false),
        ("smaa", AntiAliasing::Smaa, 1.0, false),
        ("x1.5", AntiAliasing::Off, 1.5, false),
        ("x2", AntiAliasing::Off, 2.0, false),
        ("mipmaps", AntiAliasing::Off, 1.0, true),
        ("smaa-x2-mipmaps", AntiAliasing::Smaa, 2.0, true),
    ] {
        // The textures and targets of the last one are freed first.
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let quality = ImageQuality {
            anti_aliasing,
            supersampling,
        };
        let mut options = current.clone();
        options.loader = options.loader.with_mipmaps(mipmaps);
        let timed = time_offscreen(gpu, format, options, quality, frame, size, COUNTS);
        let Ok((image, mut times)) = timed else {
            tracing::warn!("quality check: {name} failed");
            continue;
        };
        // Other programs only ever make a frame slower: the fastest and the
        // middle one say more than the mean.
        times.sort_unstable();
        let ms = |i: usize| times.get(i).map_or(0.0, |t| t.as_secs_f64() * 1000.0);
        tracing::info!(
            "quality check: {name}: {:.2} ms a frame, fastest {:.2}",
            ms(times.len() / 2),
            ms(0)
        );
        let path = folder.join(format!("quality-{name}.png"));
        let kind = image::ExtendedColorType::Rgba8;
        if let Err(e) = image::save_buffer(&path, &image, size.0, size.1, kind) {
            tracing::warn!("{}: {e}", path.display());
        }
    }
}

/// `ABYSSAL_RENDER_CHECK=1`: the GUI draw commands of the frame before the
/// screenshot against the screenshot's (a static HUD must not move between
/// frames).
fn gui_check(previous: &UiDrawList, now: &UiDrawList) {
    let changed: Vec<(usize, &abyssal_ui::DrawCmd)> = now
        .cmds
        .iter()
        .enumerate()
        .filter(|(i, c)| previous.cmds.get(*i) != Some(*c))
        .collect();
    tracing::info!(
        "GUI check: {} of {} draw commands differ from the previous frame (previous had {})",
        changed.len(),
        now.cmds.len(),
        previous.cmds.len()
    );
    for (i, cmd) in changed.iter().take(5) {
        let text = format!("{cmd:?}");
        let before = format!("{:?}", previous.cmds.get(*i));
        tracing::info!(
            "GUI check: command {i}: {} -> {}",
            before.chars().take(200).collect::<String>(),
            text.chars().take(200).collect::<String>()
        );
    }
}

/// Render-thread measurements for `--screenshot` runs (`AGENTS.md` §4):
/// when the first world frame was drawn and how long world frames took.
/// How long the renderer waited since the last count: for a new frame of the
/// client, for a free image of the window and in showing it.
#[derive(Debug, Default)]
struct Waits {
    frame: Duration,
    image: Duration,
    present: Duration,
}

#[derive(Debug, Default)]
struct FrameStats {
    /// The first counted frame was logged.
    first_frame: bool,
    last: Option<Instant>,
    /// Durations of world frames after the first, in milliseconds.
    times: Vec<f64>,
    /// CPU time recording the world frame (texture loads included), ms.
    record: Vec<f64>,
}

impl FrameStats {
    /// Counts one drawn world frame.
    fn world_frame(&mut self) {
        let now = Instant::now();
        match self.last {
            Some(last) => self.times.push((now - last).as_secs_f64() * 1000.0),
            None => tracing::info!("first world frame drawn"),
        }
        self.last = Some(now);
    }

    /// Counts the CPU time of recording one world frame.
    fn recorded(&mut self, time: Duration) {
        self.record.push(time.as_secs_f64() * 1000.0);
    }

    /// Logs the frame times, texture memory and the process's resident
    /// memory.
    fn report(&self, world: abyssal_render::TextureMemory, ui: abyssal_render::TextureMemory) {
        let mut sorted = self.times.clone();
        sorted.sort_by(f64::total_cmp);
        let at = |q: f64| {
            sorted
                .get(((sorted.len() as f64 - 1.0) * q).round() as usize)
                .copied()
                .unwrap_or(0.0)
        };
        let mean = sorted.iter().sum::<f64>() / sorted.len().max(1) as f64;
        // Linux only; elsewhere the line says "?".
        let rss = std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find_map(|l| l.strip_prefix("VmRSS:").map(|v| v.trim().to_owned()))
            })
            .unwrap_or_else(|| "?".to_owned());
        let mib = |b: u64| b as f64 / (1024.0 * 1024.0);
        let mut record = self.record.clone();
        record.sort_by(f64::total_cmp);
        let record_mean = record.iter().sum::<f64>() / record.len().max(1) as f64;
        let record_max = record.last().copied().unwrap_or(0.0);
        // The first frame loads every texture (hundreds of ms), so the mean
        // of a short run says nothing about an ordinary frame.
        let record_median = record.get(record.len() / 2).copied().unwrap_or(0.0);
        tracing::info!(
            "frame stats: {} world frames, mean {mean:.2} ms, median {:.2} ms, p95 {:.2} ms, \
             max {:.2} ms; world recording median {record_median:.3} ms, mean {record_mean:.3} ms, \
             max {record_max:.1} ms; \
             world textures {} ({:.1} MiB), GUI textures {} ({:.1} MiB); resident memory {rss}",
            sorted.len(),
            at(0.5),
            at(0.95),
            at(1.0),
            world.count,
            mib(world.bytes),
            ui.count,
            mib(ui.bytes),
        );
    }
}
