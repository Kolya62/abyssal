// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `abyssal play`: the game window.
//!
//! Phase 1 shows the renderer and text system working on the original's data:
//! the title sprite from the UI style and the main menu labels of every
//! language, each drawn with the font the original picks for that language.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_config::{DisplayMode, Settings};
use abyssal_content::{ContentPackage, ContentPath, EnabledSet};
use abyssal_font::{FontDef, GuiScale, ResolvedFont, StyleFile, TextItem, TextRenderer};
use abyssal_l10n::{TextFile, TextStore};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall, OriginalUserData};
use abyssal_render::{
    BlendMode, GpuContext, GpuOptions, Sprite, SpriteBatch, SpriteRenderer, Texture, TextureId,
    WindowSurface,
};
use abyssal_xml::{Document, Element};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

/// Menu text keys shown for every language.
const MENU_KEYS: [&str; 5] = [
    "campaignlabel",
    "multiplayerlabel",
    "tutorialbutton",
    "settings",
    "quitbutton",
];

/// Content needed by the window, loaded before it opens.
struct Content {
    install_root: PathBuf,
    fonts: HashMap<&'static str, FontDef>,
    /// (language identifier, native name, menu line).
    languages: Vec<(String, String, String)>,
    /// Title sprite per language override: texture path and source rect.
    title: Option<TitleSprite>,
}

#[derive(Debug, Clone)]
struct TitleSprite {
    texture: PathBuf,
    rect: [f32; 4],
    overrides: Vec<(Vec<String>, PathBuf, [f32; 4])>,
}

/// Runs the game window until it is closed.
pub fn run(
    settings_path: &Path,
    game_dir: Option<&Path>,
    screenshot: Option<PathBuf>,
) -> anyhow::Result<()> {
    let settings = Settings::load(settings_path).settings;
    let install_dir = game_dir
        .map(Path::to_path_buf)
        .or_else(|| settings.game.install_dir.clone());
    let install = GameInstall::discover(install_dir.as_deref())?;
    let content = load_content(&install, &settings)?;
    let event_loop = EventLoop::new()?;
    let mut app = App {
        settings,
        content,
        gfx: None,
        error: None,
        screenshot,
        frames: 0,
        exit_requested: false,
        last_frame: std::time::Instant::now(),
    };
    event_loop.run_app(&mut app)?;
    match app.error {
        Some(e) => Err(e),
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
    let title = style_docs
        .iter()
        .zip(&resolvers)
        .find_map(|((_, _, doc), resolve)| find_title(&doc.root, resolve));

    let languages = abyssal_l10n::languages(&text_files)
        .into_iter()
        .map(|(id, info)| {
            let store = TextStore::build(&text_files, &id);
            let line = MENU_KEYS
                .iter()
                .map(|k| store.get(k).unwrap_or(k).trim().to_owned())
                .collect::<Vec<_>>()
                .join("  ·  ");
            (id, info.translated_name, line)
        })
        .collect();

    Ok(Content {
        install_root: install.root.clone(),
        fonts,
        languages,
        title,
    })
}

/// Reads the `TitleText` style's sprite and its language overrides.
fn find_title(root: &Element, resolve: &dyn Fn(&str) -> Option<PathBuf>) -> Option<TitleSprite> {
    let style = std::iter::once(root)
        .chain(root.children.iter())
        .find(|e| e.is("TitleText"))?;
    let sprite = style.child("sprite")?;
    let rect = |e: &Element| -> Option<[f32; 4]> {
        let parts: Vec<f32> = e
            .attr("sourcerect")?
            .split(',')
            .filter_map(|p| abyssal_xml::values::parse_f32(p).ok())
            .collect();
        (parts.len() == 4).then(|| [parts[0], parts[1], parts[2], parts[3]])
    };
    Some(TitleSprite {
        texture: resolve(sprite.attr("texture")?)?,
        rect: rect(sprite)?,
        overrides: sprite
            .children_named("override")
            .filter_map(|o| {
                let langs = o
                    .attr("language")
                    .map(|l| {
                        abyssal_xml::values::identifier_list(l)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                Some((langs, resolve(o.attr("texture")?)?, rect(o)?))
            })
            .collect(),
    })
}

struct Gfx {
    gpu: GpuContext,
    surface: WindowSurface,
    sprites: SpriteRenderer,
    text_sprites: SpriteRenderer,
    text: TextRenderer,
    textures: HashMap<PathBuf, TextureId>,
}

struct App {
    settings: Settings,
    content: Content,
    gfx: Option<Gfx>,
    error: Option<anyhow::Error>,
    /// Save a frame to this PNG and quit.
    screenshot: Option<PathBuf>,
    frames: u32,
    exit_requested: bool,
    /// When the previous frame was presented (frame limiter).
    last_frame: std::time::Instant,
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
        let (gpu, surface) = GpuContext::new(
            Arc::clone(&window),
            &GpuOptions {
                preferred_gpu: g.gpu.clone(),
                vulkan_validation: self.settings.diagnostics.vulkan_validation,
            },
        )?;
        let surface = WindowSurface::new(&gpu, window, surface, g.vsync, self.screenshot.is_some());
        let sprites = SpriteRenderer::new(&gpu, surface.format(), BlendMode::Alpha);
        // Straight alpha for text: see docs/specs/ui-style.md §2.5 (blending).
        let text_sprites = SpriteRenderer::new(&gpu, surface.format(), BlendMode::Alpha);
        self.gfx = Some(Gfx {
            gpu,
            surface,
            sprites,
            text_sprites,
            text: TextRenderer::new()?,
            textures: HashMap::new(),
        });
        Ok(())
    }

    fn draw(&mut self) -> anyhow::Result<()> {
        let Some(gfx) = self.gfx.as_mut() else {
            return Ok(());
        };
        let (width, height) = gfx.surface.size();
        let g = &self.settings.graphics;
        let scale = GuiScale::new(width, height, g.hud_scale, g.inventory_scale);
        let text_scale = g.text_scale;
        let ui_language =
            abyssal_l10n::fluent::effective_language(self.settings.language.as_deref())
                .original
                .to_owned();

        let mut sprite_batch = SpriteBatch::default();
        let mut text_batch = SpriteBatch::default();
        let mut y = 40.0 * scale.y_scale;

        if let Some(title) = &self.content.title {
            let (path, rect) = title
                .overrides
                .iter()
                .find(|(langs, _, _)| langs.iter().any(|l| l.eq_ignore_ascii_case(&ui_language)))
                .map_or((&title.texture, title.rect), |(_, p, r)| (p, *r));
            if let Some(id) = texture(gfx, path) {
                let (tw, th) = gfx
                    .sprites
                    .texture(id)
                    .map_or((1.0, 1.0), |t| (t.width as f32, t.height as f32));
                let w = rect[2] * scale.scale * 0.6;
                let h = rect[3] * scale.scale * 0.6;
                sprite_batch.push(
                    id,
                    Sprite {
                        dst: [(width as f32 - w) / 2.0, y, w, h],
                        uv: [rect[0] / tw, rect[1] / th, rect[2] / tw, rect[3] / th],
                        color: [1.0; 4],
                    },
                );
                y += h + 30.0 * scale.y_scale;
            }
        }

        let resolve = |slot: &str, language: &str| {
            self.content.fonts.get(slot).map(|def| {
                ResolvedFont::resolve(
                    def,
                    language,
                    width,
                    height,
                    text_scale,
                    &self.content.install_root,
                )
            })
        };
        let left = 80.0 * scale.x_scale;
        // Second column starts after the widest heading.
        let mut column = 0.0_f32;
        for (language, native, _) in &self.content.languages {
            if let Some(heading) = resolve("SubHeadingFont", language) {
                let (w, _) = gfx
                    .text
                    .measure(&heading, &format!("{native} ({language})"))?;
                column = column.max(w);
            }
        }
        let column = left + column + 40.0 * scale.x_scale;
        for (language, native, line) in &self.content.languages {
            let (Some(heading), Some(body)) = (
                resolve("SubHeadingFont", language),
                resolve("Font", language),
            ) else {
                continue;
            };
            let label = format!("{native} ({language})");
            gfx.text.draw(
                &gfx.gpu,
                &mut gfx.text_sprites,
                &mut text_batch,
                &TextItem {
                    font: &heading,
                    text: &label,
                    origin: [left, y],
                    color: [0.94, 0.74, 0.36, 1.0],
                },
            )?;
            let (_, h) = gfx.text.measure(&heading, &label)?;
            gfx.text.draw(
                &gfx.gpu,
                &mut gfx.text_sprites,
                &mut text_batch,
                &TextItem {
                    font: &body,
                    text: line,
                    origin: [column, y],
                    color: [0.86, 0.9, 0.9, 1.0],
                },
            )?;
            y += h.max(20.0) + 6.0 * scale.y_scale;
        }

        if let Some(font) = resolve("Font", &ui_language) {
            let info = format!(
                "abyssal {}  —  {}  —  {width}×{height}, GUI scale {:.3}, font {} px  —  Esc: quit",
                abyssal_core::ENGINE_VERSION,
                gfx.gpu.adapter.get_info().name,
                scale.scale,
                font.main.as_ref().map_or(0, |m| m.px),
            );
            gfx.text.draw(
                &gfx.gpu,
                &mut gfx.text_sprites,
                &mut text_batch,
                &TextItem {
                    font: &font,
                    text: &info,
                    origin: [left, height as f32 - 40.0 * scale.y_scale],
                    color: [0.6, 0.65, 0.7, 1.0],
                },
            )?;
        }

        let Some(frame) = gfx.surface.acquire(&gfx.gpu) else {
            return Ok(());
        };
        let view = frame
            .texture
            .create_view(&abyssal_render::wgpu::TextureViewDescriptor::default());
        let mut encoder = gfx.gpu.device.create_command_encoder(
            &abyssal_render::wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            },
        );
        {
            let mut pass = encoder.begin_render_pass(&abyssal_render::wgpu::RenderPassDescriptor {
                label: Some("main"),
                color_attachments: &[Some(abyssal_render::wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: abyssal_render::wgpu::Operations {
                        load: abyssal_render::wgpu::LoadOp::Clear(abyssal_render::wgpu::Color {
                            r: 0.01,
                            g: 0.03,
                            b: 0.06,
                            a: 1.0,
                        }),
                        store: abyssal_render::wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            gfx.sprites
                .draw(&gfx.gpu, &mut pass, &sprite_batch, (width, height));
            gfx.text_sprites
                .draw(&gfx.gpu, &mut pass, &text_batch, (width, height));
        }
        gfx.gpu.queue.submit([encoder.finish()]);
        self.frames += 1;
        // A few frames first, so dynamic glyph pages are uploaded.
        if let Some(path) = self.screenshot.as_ref().filter(|_| self.frames >= 3) {
            let rgba = abyssal_render::read_rgba(&gfx.gpu, &frame.texture)?;
            image::save_buffer(path, &rgba, width, height, image::ExtendedColorType::Rgba8)?;
            tracing::info!("screenshot saved to {}", path.display());
            self.exit_requested = true;
        }
        gfx.surface.window().pre_present_notify();
        gfx.gpu.queue.present(frame);
        let g = &self.settings.graphics;
        if !g.vsync && g.frame_limit > 0 {
            let frame_time = std::time::Duration::from_secs_f64(1.0 / f64::from(g.frame_limit));
            if let Some(rest) = frame_time.checked_sub(self.last_frame.elapsed()) {
                std::thread::sleep(rest);
            }
        }
        self.last_frame = std::time::Instant::now();
        gfx.surface.window().request_redraw();
        Ok(())
    }
}

/// Loads a texture from the install once.
fn texture(gfx: &mut Gfx, path: &Path) -> Option<TextureId> {
    if let Some(id) = gfx.textures.get(path) {
        return Some(*id);
    }
    let bytes = std::fs::read(path).ok()?;
    let texture = match Texture::from_image_bytes(&gfx.gpu, &bytes, &path.display().to_string()) {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!("{}: {e}", path.display());
            return None;
        }
    };
    let id = gfx.sprites.add_texture(&gfx.gpu, texture);
    gfx.textures.insert(path.to_path_buf(), id);
    Some(id)
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gfx.is_none()
            && let Err(e) = self.create(event_loop)
        {
            self.error = Some(e);
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested
            | WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(NamedKey::Escape),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(gfx) = self.gfx.as_mut() {
                    gfx.surface.resize(&gfx.gpu, size.width, size.height);
                    gfx.surface.window().request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.draw() {
                    self.error = Some(e);
                    event_loop.exit();
                }
                if self.exit_requested {
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }
}
