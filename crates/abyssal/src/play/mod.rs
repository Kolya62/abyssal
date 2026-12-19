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
    /// Tutorials in list order.
    pub tutorials: Vec<abyssal_ui::screens::tutorials::TutorialInfo>,
    /// Root element of `Content/Texts/Credits.xml`.
    pub credits: Option<abyssal_xml::Element>,
}

/// Scripted input for screenshot tests.
#[derive(Debug, Clone, Default)]
pub struct TestInput {
    /// Clicks, in order.
    pub click: Vec<[f32; 2]>,
    /// Final pointer position.
    pub hover: Option<[f32; 2]>,
    /// Frames drawn before the screenshot.
    pub screenshot_frame: u32,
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
        settings_path: settings_path.to_path_buf(),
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
    let mut tutorial_docs: Vec<(&ContentPackage, &Document)> = Vec::new();
    for report in &loaded {
        let owner = &selected[report.package];
        for (entry, result) in &report.files {
            let Ok(file) = result else { continue };
            let Some(doc) = &file.document else { continue };
            if entry.kind.eq_ignore_ascii_case("uistyle") {
                style_docs.push((report.package, owner, doc));
            } else if entry.kind.eq_ignore_ascii_case("text") {
                text_files.push(TextFile::from_element(&doc.root));
            } else if entry.kind.eq_ignore_ascii_case("tutorials") {
                tutorial_docs.push((owner, doc));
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

    // Highest priority first, as the packages are ordered.
    let tutorial_files = tutorial_docs
        .iter()
        .filter_map(|(owner, doc)| {
            let resolve = resolve_for(owner);
            abyssal_ui::screens::tutorials::parse_file(&doc.root, &resolve)
                .map_err(|e| tracing::error!("{}: {e}", owner.name))
                .ok()
        })
        .collect();
    let tutorials = abyssal_ui::screens::tutorials::combine(tutorial_files);
    // The credits file has a fixed path in the install (main-menu.md §5.7).
    let credits = resolver
        .resolve(&install.root.join("Content/Texts/Credits.xml"))
        .and_then(|r| std::fs::read(r.path).ok())
        .and_then(|bytes| Document::parse_bytes(&bytes).ok())
        .map(|doc| doc.root);

    Ok(Content {
        install_root: install.root.clone(),
        fonts,
        styles,
        text_files,
        tutorials,
        credits,
    })
}

/// Events sent to the main thread by the other threads.
#[derive(Debug)]
pub enum UserEvent {
    /// Close the window; with an error message if a thread failed.
    Exit(Option<String>),
    /// Settings were applied: change the window mode and frame pacing.
    ApplyGraphics(Box<abyssal_config::GraphicsSettings>),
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
    /// Where settings are saved.
    settings_path: PathBuf,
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
        // An automatic size in windowed mode fills the screen like the
        // original's desktop-sized window.
        attributes = match fullscreen(g.display_mode, monitor.as_ref(), (width, height)) {
            None => attributes.with_maximized(g.auto_size()),
            some => attributes.with_fullscreen(some),
        };
        let system = system_info(&monitors, monitor.as_ref());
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
            screenshot_frame: self.script.screenshot_frame.max(1),
        };
        let proxy = self.proxy.clone();
        let render = std::thread::Builder::new()
            .name("render".into())
            .spawn(move || render::run(setup, frames_out, render_rx, proxy))?;
        let proxy = self.proxy.clone();
        let settings = self.settings.clone();
        let setup = client::ClientSetup {
            settings,
            settings_path: self.settings_path.clone(),
            system,
            size,
            rate_hz: rate,
        };
        let client = std::thread::Builder::new()
            .name("client".into())
            .spawn(move || client::run(content, setup, input_rx, frames_in, proxy))?;
        // Scripted input: each click is a press and a release in separate
        // GUI updates (the client applies one input batch per update).
        for point in &self.script.click {
            let _ = input_tx.send(InputEvent::PointerMoved(*point));
            let _ = input_tx.send(InputEvent::Barrier);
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

    /// Applies display mode, size, display and pacing without a restart
    /// (`settings.md` §7.3, `settings-menu.md` §11.5).
    fn apply_graphics(
        &mut self,
        event_loop: &ActiveEventLoop,
        g: &abyssal_config::GraphicsSettings,
    ) {
        let Some(running) = &self.running else { return };
        let monitors: Vec<_> = event_loop.available_monitors().collect();
        let monitor = usize::try_from(g.display)
            .ok()
            .and_then(|i| monitors.get(i).cloned())
            .or_else(|| monitors.first().cloned());
        let desktop = monitor
            .as_ref()
            .map_or((1920, 1080), |m| (m.size().width, m.size().height));
        let size = g.window_size(desktop);
        match fullscreen(g.display_mode, monitor.as_ref(), size) {
            None => {
                running.window.set_fullscreen(None);
                if g.auto_size() {
                    running.window.set_maximized(true);
                } else {
                    let _ = running
                        .window
                        .request_inner_size(winit::dpi::PhysicalSize::new(size.0, size.1));
                }
            }
            some => running.window.set_fullscreen(some),
        }
        let _ = running.render.send(render::RenderMsg::Pacing {
            vsync: g.vsync,
            frame_limit: u32::try_from(g.frame_limit).unwrap_or(0),
        });
        self.settings.graphics = g.clone();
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
                    code: key_table_name(&event.logical_key, event.physical_key),
                }
            }
            WindowEvent::Focused(focused) => InputEvent::Focused(focused),
            _ => return,
        };
        let _ = running.input.send(input);
    }
}

/// The fullscreen mode for a display mode; `None` = windowed.
fn fullscreen(
    mode: DisplayMode,
    monitor: Option<&winit::monitor::MonitorHandle>,
    (width, height): (u32, u32),
) -> Option<Fullscreen> {
    match mode {
        DisplayMode::Windowed => None,
        DisplayMode::BorderlessWindowed => Some(Fullscreen::Borderless(monitor.cloned())),
        DisplayMode::Fullscreen => {
            // Exclusive mode with the closest video mode of that size.
            let video = monitor.and_then(|m| {
                m.video_modes()
                    .filter(|v| v.size().width == width && v.size().height == height)
                    .max_by_key(|v| (v.bit_depth(), v.refresh_rate_millihertz()))
            });
            match video {
                Some(v) => Some(Fullscreen::Exclusive(v)),
                None => {
                    tracing::warn!("no {width}×{height} video mode; using borderless fullscreen");
                    Some(Fullscreen::Borderless(monitor.cloned()))
                }
            }
        }
    }
}

/// Resolutions and monitor names for the settings menu
/// (`settings.md` §7.1–7.2).
fn system_info(
    monitors: &[winit::monitor::MonitorHandle],
    current: Option<&winit::monitor::MonitorHandle>,
) -> client::System {
    let mut resolutions: Vec<(u32, u32)> = current
        .map(|m| {
            m.video_modes()
                .filter(|v| v.bit_depth() >= 24)
                .map(|v| (v.size().width, v.size().height))
                .filter(|(w, h)| *w >= 1024 && *h >= 540)
                .collect()
        })
        .unwrap_or_default();
    resolutions.sort_unstable();
    resolutions.dedup();
    let displays = monitors
        .iter()
        .enumerate()
        .map(|(i, m)| m.name().unwrap_or_else(|| format!("Display {i}")))
        .collect();
    client::System {
        resolutions,
        displays,
    }
}

/// The original's name of a key (`key-bindings.md` §8): letters by the
/// character the layout produces, other keys by their physical position.
fn key_table_name(logical: &Key, physical: winit::keyboard::PhysicalKey) -> Option<String> {
    use winit::keyboard::{KeyCode as C, PhysicalKey};
    if let Key::Character(c) = logical {
        let mut chars = c.chars();
        if let (Some(ch), None) = (chars.next(), chars.next())
            && ch.is_ascii_alphabetic()
        {
            return Some(ch.to_ascii_uppercase().to_string());
        }
    }
    let PhysicalKey::Code(code) = physical else {
        return None;
    };
    let name = format!("{code:?}");
    if let Some(d) = name.strip_prefix("Digit") {
        return Some(format!("D{d}"));
    }
    if let Some(l) = name.strip_prefix("Key") {
        return Some(l.to_owned());
    }
    if let Some(n) = name.strip_prefix("Numpad")
        && n.len() == 1
    {
        return Some(format!("NumPad{n}"));
    }
    if name.starts_with('F') && name[1..].parse::<u8>().is_ok() {
        return Some(name);
    }
    let mapped = match code {
        C::ShiftLeft => "LeftShift",
        C::ShiftRight => "RightShift",
        C::ControlLeft => "LeftControl",
        C::ControlRight => "RightControl",
        C::AltLeft => "LeftAlt",
        C::AltRight => "RightAlt",
        C::SuperLeft => "LeftWindows",
        C::SuperRight => "RightWindows",
        C::Space => "Space",
        C::Tab => "Tab",
        C::Enter | C::NumpadEnter => "Enter",
        C::Backspace => "Back",
        C::Escape => "Escape",
        C::Delete => "Delete",
        C::Insert => "Insert",
        C::Home => "Home",
        C::End => "End",
        C::PageUp => "PageUp",
        C::PageDown => "PageDown",
        C::ArrowUp => "Up",
        C::ArrowDown => "Down",
        C::ArrowLeft => "Left",
        C::ArrowRight => "Right",
        C::CapsLock => "CapsLock",
        C::NumLock => "NumLock",
        C::ScrollLock => "Scroll",
        C::PrintScreen => "PrintScreen",
        C::Pause => "Pause",
        C::ContextMenu => "Apps",
        C::Minus => "OemMinus",
        C::Equal => "OemPlus",
        C::BracketLeft => "OemOpenBrackets",
        C::BracketRight => "OemCloseBrackets",
        C::Backslash => "OemPipe",
        C::Semicolon => "OemSemicolon",
        C::Quote => "OemQuotes",
        C::Comma => "OemComma",
        C::Period => "OemPeriod",
        C::Slash => "OemQuestion",
        C::Backquote => "OemTilde",
        C::IntlBackslash => "OemBackslash",
        C::NumpadAdd => "Add",
        C::NumpadSubtract => "Subtract",
        C::NumpadMultiply => "Multiply",
        C::NumpadDivide => "Divide",
        C::NumpadDecimal => "Decimal",
        _ => return None,
    };
    Some(mapped.to_owned())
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
            UserEvent::ApplyGraphics(g) => self.apply_graphics(event_loop, &g),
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
