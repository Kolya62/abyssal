// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `abyssal play`: the game window.
//!
//! The main thread only runs the window's event loop; the GUI lives on the
//! client thread and the GPU on the render thread
//! (`docs/adr/0005-client-threads-and-ui-draw-lists.md`).

mod client;
mod render;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_config::{DisplayMode, Settings};
use abyssal_content::{ContentPackage, ContentPath, EnabledSet};
use abyssal_font::{FontDef, StyleFile};
use abyssal_l10n::TextFile;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall, OriginalUserData};
use abyssal_render::GpuOptions;
use abyssal_ui::{InputEvent, MouseButton, StyleRegistry, StyleSource, UiDrawList};
use abyssal_xml::Document;
use crossbeam_channel::Sender;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

/// Content needed by the window, loaded before it opens.
pub struct Content {
    /// Install root.
    pub install_root: PathBuf,
    /// Font slots.
    pub fonts: HashMap<&'static str, FontDef>,
    /// Component styles, colours and sprite slots.
    pub styles: StyleRegistry,
    /// Text files of all enabled packages (rebuilt into a store per
    /// language).
    pub text_files: Vec<TextFile>,
}

/// Scripted input for screenshot tests.
#[derive(Debug, Clone, Default)]
pub struct TestInput {
    /// Clicks, in order.
    pub click: Vec<[f32; 2]>,
    /// Final pointer position.
    pub hover: Option<[f32; 2]>,
}

/// Runs the game window until it is closed.
pub fn run(
    settings_path: &Path,
    game_dir: Option<&Path>,
    screenshot: Option<PathBuf>,
    script: TestInput,
) -> anyhow::Result<()> {
    let settings = Settings::load(settings_path).settings;
    let install_dir = game_dir
        .map(Path::to_path_buf)
        .or_else(|| settings.game.install_dir.clone());
    let install = GameInstall::discover(install_dir.as_deref())?;
    let content = load_content(&install, &settings)?;
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    let mut app = App {
        proxy: event_loop.create_proxy(),
        settings,
        content: Some(content),
        screenshot,
        script,
        running: None,
        error: None,
    };
    event_loop.run_app(&mut app)?;
    if let Some(running) = app.running.take() {
        running.join();
    }
    match app.error {
        Some(e) => Err(anyhow::anyhow!(e)),
        None => Ok(()),
    }
}

fn load_content(install: &GameInstall, settings: &Settings) -> anyhow::Result<Content> {
    let user = OriginalUserData::locate().filter(OriginalUserData::exists);
    let discovery =
        abyssal_content::discover(install, user.as_ref(), &settings.game.extra_mod_dirs);
    let packages = &discovery.packages;
    let enabled = EnabledSet::read(&install.root, packages)
        .ok_or_else(|| anyhow::anyhow!("no Vanilla package"))?;
    let order: Vec<usize> = enabled.in_priority_order().collect();
    let selected: Vec<ContentPackage> = order.iter().map(|&i| packages[i].clone()).collect();
    let resolver = CaseInsensitiveResolver::new();
    let loaded = abyssal_content::load_package_files(&selected, packages, &install.root, &resolver);

    let mut style_docs: Vec<(usize, &ContentPackage, &Document)> = Vec::new();
    let mut text_files = Vec::new();
    for report in &loaded {
        let owner = &selected[report.package];
        for (entry, result) in &report.files {
            let Ok(file) = result else { continue };
            let Some(doc) = &file.document else { continue };
            if entry.kind.eq_ignore_ascii_case("uistyle") {
                style_docs.push((report.package, owner, doc));
            } else if entry.kind.eq_ignore_ascii_case("text") {
                text_files.push(TextFile::from_element(&doc.root));
            }
        }
    }

    let root = install.root.clone();
    let resolve_for = |owner: &ContentPackage| {
        let root = root.clone();
        let owner = owner.clone();
        let installed = packages.clone();
        let resolver = &resolver;
        move |raw: &str| -> Option<PathBuf> {
            let wanted = ContentPath::new(raw)
                .resolve(&owner, &root, &installed)
                .ok()?;
            resolver.resolve(&wanted).map(|r| r.path)
        }
    };
    let resolvers: Vec<_> = style_docs
        .iter()
        .map(|(_, owner, _)| resolve_for(owner))
        .collect();
    let files: Vec<StyleFile<'_>> = style_docs
        .iter()
        .zip(&resolvers)
        .map(|((priority, _, doc), resolve)| StyleFile {
            root: &doc.root,
            priority: *priority,
            resolve,
        })
        .collect();
    let fonts = abyssal_font::collect_fonts(&files);
    let sources: Vec<StyleSource<'_>> = style_docs
        .iter()
        .zip(&resolvers)
        .map(|((priority, _, doc), resolve)| StyleSource {
            root: &doc.root,
            priority: *priority,
            resolve,
        })
        .collect();
    let styles = StyleRegistry::build(&sources);
    tracing::info!("{} UI styles", styles.len());

    Ok(Content {
        install_root: install.root.clone(),
        fonts,
        styles,
        text_files,
    })
}

/// Events sent to the main thread by the other threads.
#[derive(Debug)]
pub enum UserEvent {
    /// Close the window; with an error message if a thread failed.
    Exit(Option<String>),
}

/// The window and the threads working for it.
struct Running {
    window: Arc<Window>,
    input: Sender<InputEvent>,
    render: Sender<render::RenderMsg>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Running {
    /// Stops the threads (dropping their channels) and waits for them.
    fn join(self) {
        let Self {
            window,
            input,
            render,
            threads,
        } = self;
        drop((input, render));
        for thread in threads {
            if thread.join().is_err() {
                tracing::error!("a client thread panicked");
            }
        }
        drop(window);
    }
}

struct App {
    proxy: EventLoopProxy<UserEvent>,
    settings: Settings,
    /// Moved to the client thread when the window opens.
    content: Option<Content>,
    /// Save a frame to this PNG and quit.
    screenshot: Option<PathBuf>,
    /// Scripted input sent once the GUI is up.
    script: TestInput,
    running: Option<Running>,
    error: Option<String>,
}

impl App {
    fn create(&mut self, event_loop: &ActiveEventLoop) -> anyhow::Result<()> {
        let g = &self.settings.graphics;
        // `display` picks the monitor; an index out of range means display 0
        // (docs/specs/settings.md §7.2).
        let monitors: Vec<_> = event_loop.available_monitors().collect();
        let monitor = usize::try_from(g.display)
            .ok()
            .and_then(|i| monitors.get(i).cloned())
            .or_else(|| monitors.first().cloned())
            .or_else(|| event_loop.primary_monitor());
        let desktop = monitor
            .as_ref()
            .map_or((1920, 1080), |m| (m.size().width, m.size().height));
        let (width, height) = g.window_size(desktop);
        let mut attributes = Window::default_attributes()
            .with_title("abyssal")
            .with_inner_size(winit::dpi::PhysicalSize::new(width, height));
        attributes = match g.display_mode {
            // An automatic size in windowed mode fills the screen like the
            // original's desktop-sized window.
            DisplayMode::Windowed => attributes.with_maximized(g.auto_size()),
            DisplayMode::BorderlessWindowed => {
                attributes.with_fullscreen(Some(Fullscreen::Borderless(monitor.clone())))
            }
            DisplayMode::Fullscreen => {
                // Exclusive mode with the closest video mode of that size.
                let mode = monitor.as_ref().and_then(|m| {
                    m.video_modes()
                        .filter(|v| v.size().width == width && v.size().height == height)
                        .max_by_key(|v| (v.bit_depth(), v.refresh_rate_millihertz()))
                });
                match mode {
                    Some(mode) => attributes.with_fullscreen(Some(Fullscreen::Exclusive(mode))),
                    None => {
                        tracing::warn!(
                            "no {width}×{height} video mode; using borderless fullscreen"
                        );
                        attributes.with_fullscreen(Some(Fullscreen::Borderless(monitor.clone())))
                    }
                }
            }
        };
        let window = Arc::new(event_loop.create_window(attributes)?);
        let size = window.inner_size();
        let size = (size.width, size.height);

        // The GUI updates as often as the display shows frames; with vsync off
        // the frame limit decides. The simulation keeps the original's 60 Hz.
        let refresh = window
            .current_monitor()
            .or(monitor)
            .and_then(|m| m.refresh_rate_millihertz())
            .map_or(60, |mhz| ((mhz + 500) / 1000).max(1));
        // A frame limit of 0 or less means unlimited (docs/specs/settings.md).
        let frame_limit = u32::try_from(g.frame_limit).unwrap_or(0);
        let rate = if !g.vsync && frame_limit > 0 {
            frame_limit
        } else {
            refresh
        };
        tracing::info!("display {refresh} Hz, GUI updates at {rate} Hz");

        let content = self
            .content
            .take()
            .ok_or_else(|| anyhow::anyhow!("window created twice"))?;
        let (frames_in, frames_out) = triple_buffer::triple_buffer(&UiDrawList::default());
        let (input_tx, input_rx) = crossbeam_channel::unbounded();
        let (render_tx, render_rx) = crossbeam_channel::unbounded();
        let setup = render::RenderSetup {
            window: Arc::clone(&window),
            options: GpuOptions {
                preferred_gpu: g.gpu.clone(),
                vulkan_validation: self.settings.diagnostics.vulkan_validation,
            },
            vsync: g.vsync,
            frame_limit,
            screenshot: self.screenshot.clone(),
        };
        let proxy = self.proxy.clone();
        let render = std::thread::Builder::new()
            .name("render".into())
            .spawn(move || render::run(setup, frames_out, render_rx, proxy))?;
        let proxy = self.proxy.clone();
        let settings = self.settings.clone();
        let client = std::thread::Builder::new()
            .name("client".into())
            .spawn(move || {
                client::run(content, settings, size, rate, input_rx, frames_in, proxy)
            })?;
        // Scripted input: each click is a press and a release in separate
        // GUI updates (the client applies one input batch per update).
        for point in &self.script.click {
            let _ = input_tx.send(InputEvent::PointerMoved(*point));
            let _ = input_tx.send(InputEvent::Button {
                button: MouseButton::Left,
                pressed: true,
            });
            let _ = input_tx.send(InputEvent::Barrier);
            let _ = input_tx.send(InputEvent::Button {
                button: MouseButton::Left,
                pressed: false,
            });
            let _ = input_tx.send(InputEvent::Barrier);
        }
        if let Some(point) = self.script.hover {
            let _ = input_tx.send(InputEvent::PointerMoved(point));
        }
        self.running = Some(Running {
            window,
            input: input_tx,
            render: render_tx,
            threads: vec![client, render],
        });
        Ok(())
    }

    /// Forwards a window event to the thread that handles it.
    fn forward(&self, event: WindowEvent) {
        let Some(running) = &self.running else {
            return;
        };
        let scripted = !self.script.click.is_empty() || self.script.hover.is_some();
        let input = match event {
            // A scripted test ignores the real mouse.
            WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorLeft { .. }
            | WindowEvent::MouseInput { .. }
                if scripted =>
            {
                return;
            }
            WindowEvent::Resized(size) => {
                let _ = running
                    .render
                    .send(render::RenderMsg::Resized(size.width, size.height));
                InputEvent::Resized(size.width, size.height)
            }
            WindowEvent::CursorMoved { position, .. } => {
                InputEvent::PointerMoved([position.x as f32, position.y as f32])
            }
            WindowEvent::CursorLeft { .. } => InputEvent::PointerLeft,
            WindowEvent::MouseInput { state, button, .. } => InputEvent::Button {
                button: match button {
                    winit::event::MouseButton::Left => MouseButton::Left,
                    winit::event::MouseButton::Right => MouseButton::Right,
                    winit::event::MouseButton::Middle => MouseButton::Middle,
                    winit::event::MouseButton::Back => MouseButton::Other(3),
                    winit::event::MouseButton::Forward => MouseButton::Other(4),
                    winit::event::MouseButton::Other(n) => MouseButton::Other(n),
                },
                pressed: state == ElementState::Pressed,
            },
            WindowEvent::MouseWheel { delta, .. } => InputEvent::Wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => y,
                // Roughly one line per 40 pixels of touchpad scrolling.
                MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
            }),
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed
                    && let Some(text) = event
                        .text
                        .as_ref()
                        .filter(|t| !t.chars().any(char::is_control))
                {
                    let _ = running.input.send(InputEvent::Text(text.to_string()));
                }
                InputEvent::Key {
                    key: key(&event.logical_key),
                    pressed: event.state == ElementState::Pressed,
                    repeat: event.repeat,
                }
            }
            WindowEvent::Focused(focused) => InputEvent::Focused(focused),
            _ => return,
        };
        let _ = running.input.send(input);
    }
}

/// The GUI's name for a winit key.
fn key(key: &Key) -> abyssal_ui::Key {
    use abyssal_ui::Key as K;
    match key {
        Key::Named(NamedKey::Escape) => K::Escape,
        Key::Named(NamedKey::Enter) => K::Enter,
        Key::Named(NamedKey::Tab) => K::Tab,
        Key::Named(NamedKey::Backspace) => K::Backspace,
        Key::Named(NamedKey::Delete) => K::Delete,
        Key::Named(NamedKey::ArrowLeft) => K::Left,
        Key::Named(NamedKey::ArrowRight) => K::Right,
        Key::Named(NamedKey::ArrowUp) => K::Up,
        Key::Named(NamedKey::ArrowDown) => K::Down,
        Key::Named(NamedKey::Home) => K::Home,
        Key::Named(NamedKey::End) => K::End,
        Key::Character(c) => K::Character(c.to_lowercase()),
        other => K::Other(format!("{other:?}")),
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.running.is_none()
            && self.content.is_some()
            && let Err(e) = self.create(event_loop)
        {
            self.error = Some(format!("{e:#}"));
            event_loop.exit();
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Exit(error) => {
                if self.error.is_none() {
                    self.error = error;
                }
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            // The render thread draws continuously; nothing to do here.
            WindowEvent::RedrawRequested => {}
            event => self.forward(event),
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(running) = self.running.take() {
            running.join();
        }
    }
}
