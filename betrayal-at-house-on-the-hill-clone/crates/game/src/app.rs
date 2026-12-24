//! Window and event handling.

use std::sync::Arc;

use glam::vec2;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::platform::web::WindowAttributesExtWebSys;
use winit::window::{Window, WindowId};

use crate::demo::Demo;
use crate::gfx::{DrawList, LoadedBundle, Renderer, RendererError, Scene};
use crate::loader::{LoadError, load_bundle};
use crate::map::Key;

const CANVAS_ID: &str = "canvas";
/// The small bundle with what the loading screen needs.
const BOOT_BUNDLE: &str = "boot";
const MAIN_BUNDLE: &str = "main";
/// A touchpad reports pixels; this many make one notch of a wheel.
const PIXELS_PER_NOTCH: f64 = 100.0;
/// The longest step taken at once, so a tab coming back does not jump.
const MAX_STEP: f32 = 0.1;

/// Events the app sends to itself.
pub enum UserEvent {
    RendererReady(Box<Result<Renderer, RendererError>>),
    BundleLoaded {
        name: &'static str,
        result: Result<LoadedBundle, LoadError>,
    },
}

#[derive(Debug, thiserror::Error)]
enum AppError {
    #[error("the page has no <canvas id=\"{CANVAS_ID}\">")]
    MissingCanvas,
    #[error("failed to create the window: {0}")]
    CreateWindow(#[from] winit::error::OsError),
}

/// Debugging switches, from the page's query string.
#[derive(Default)]
struct Options {
    /// `?webgl`: use the fallback even where WebGPU works.
    force_gl: bool,
    /// `?delay=ms`: hold back the main bundle, to look at the loading screen.
    delay_ms: i32,
    /// `?haunt=N`: start in the middle of haunt N, with `&players=P` (3 by default).
    haunt: Option<u32>,
    players: Option<usize>,
}

impl Options {
    fn from_page() -> Self {
        let query = web_sys::window()
            .and_then(|window| window.location().search().ok())
            .unwrap_or_default();
        let mut options = Self::default();
        for part in query.trim_start_matches('?').split('&') {
            if part == "webgl" {
                options.force_gl = true;
            } else if let Some(delay) = part.strip_prefix("delay=") {
                options.delay_ms = delay.parse().unwrap_or_default();
            } else if let Some(haunt) = part.strip_prefix("haunt=") {
                options.haunt = haunt.parse().ok();
            } else if let Some(players) = part.strip_prefix("players=") {
                options.players = players.parse().ok();
            }
        }
        options
    }
}

async fn sleep(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, reject| {
        let scheduled = web_sys::window().map(|window| {
            window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms)
        });
        if !matches!(scheduled, Some(Ok(_))) {
            // Nothing to wait on; rejecting ends the wait.
            let _ = reject.call0(&wasm_bindgen::JsValue::NULL);
        }
    });
    if let Err(error) = JsFuture::from(promise).await {
        tracing::warn!(?error, "could not delay");
    }
}

/// Seconds since the page loaded.
fn now() -> f32 {
    web_sys::window()
        .and_then(|window| window.performance())
        .map_or(0.0, |performance| (performance.now() / 1000.0) as f32)
}

fn key(code: KeyCode) -> Option<Key> {
    Some(match code {
        KeyCode::ArrowLeft | KeyCode::KeyA => Key::Left,
        KeyCode::ArrowRight | KeyCode::KeyD => Key::Right,
        KeyCode::ArrowUp | KeyCode::KeyW => Key::Up,
        KeyCode::ArrowDown | KeyCode::KeyS => Key::Down,
        KeyCode::Equal | KeyCode::NumpadAdd => Key::ZoomIn,
        KeyCode::Minus | KeyCode::NumpadSubtract => Key::ZoomOut,
        KeyCode::KeyQ => Key::TurnLeft,
        KeyCode::KeyE => Key::TurnRight,
        KeyCode::Space | KeyCode::Enter | KeyCode::NumpadEnter => Key::EndTurn,
        KeyCode::Escape => Key::Cancel,
        _ => return None,
    })
}

/// Keeps the browser's menu from opening on a right click, which drags the map.
fn suppress_context_menu(canvas: &web_sys::HtmlCanvasElement) {
    let cancel = Closure::<dyn Fn(web_sys::Event)>::new(|event: web_sys::Event| {
        event.prevent_default();
    });
    match canvas.add_event_listener_with_callback("contextmenu", cancel.as_ref().unchecked_ref()) {
        // The listener lives as long as the page.
        Ok(()) => cancel.forget(),
        Err(error) => tracing::warn!(?error, "could not suppress the context menu"),
    }
}

struct Graphics {
    renderer: Renderer,
    demo: Demo,
    /// When the last frame was drawn, in seconds.
    last_frame: f32,
}

impl Graphics {
    /// Returns `false` if nothing could be drawn yet.
    fn draw(&mut self) -> bool {
        let time = now();
        let viewport = self.renderer.viewport();
        let dt = (time - self.last_frame).min(MAX_STEP);
        self.demo.update(dt, viewport, self.renderer.sprites_mut());
        self.last_frame = time;

        let mut world = DrawList::new(self.renderer.sprites());
        let mut ui = DrawList::new(self.renderer.sprites());
        self.demo.draw(&mut world, &mut ui, viewport, time);
        let (world, ui) = (world.finish(), ui.finish());
        let (world_camera, ui_camera) = self.demo.cameras(viewport);
        self.renderer.render(&[
            Scene {
                quads: &world,
                camera: world_camera,
            },
            Scene {
                quads: &ui,
                camera: ui_camera,
            },
        ])
    }
}

pub struct App {
    proxy: EventLoopProxy<UserEvent>,
    options: Options,
    window: Option<Arc<Window>>,
    graphics: Option<Graphics>,
}

impl App {
    pub fn new(proxy: EventLoopProxy<UserEvent>) -> Self {
        Self {
            proxy,
            options: Options::from_page(),
            window: None,
            graphics: None,
        }
    }

    fn create_window(event_loop: &ActiveEventLoop) -> Result<Window, AppError> {
        let canvas = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id(CANVAS_ID))
            .and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok())
            .ok_or(AppError::MissingCanvas)?;
        // So key presses arrive without clicking first.
        if canvas.focus().is_err() {
            tracing::debug!("could not focus the canvas");
        }
        suppress_context_menu(&canvas);
        // winit otherwise cancels every event on the canvas, which covers the page, so F12,
        // the context menu and browser shortcuts stop working. There is nothing to scroll.
        let attributes = Window::default_attributes()
            .with_canvas(Some(canvas))
            .with_prevent_default(false);
        Ok(event_loop.create_window(attributes)?)
    }

    fn load(&self, name: &'static str, delay_ms: i32) {
        let proxy = self.proxy.clone();
        spawn_local(async move {
            if delay_ms > 0 {
                sleep(delay_ms).await;
            }
            let result = load_bundle(name).await;
            if proxy
                .send_event(UserEvent::BundleLoaded { name, result })
                .is_err()
            {
                tracing::warn!(name, "event loop closed before the bundle arrived");
            }
        });
    }

    fn input(&mut self, event: WindowEvent) {
        let Some(graphics) = &mut self.graphics else {
            return;
        };
        let viewport = graphics.renderer.viewport();
        match event {
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(code),
                        state,
                        repeat,
                        ..
                    },
                ..
            } => {
                if let Some(key) = key(code) {
                    let pressed = state == ElementState::Pressed;
                    graphics.demo.key(key, pressed, repeat, viewport);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let at = vec2(position.x as f32, position.y as f32);
                graphics.demo.cursor_moved(Some(at), viewport);
            }
            WindowEvent::CursorLeft { .. } => graphics.demo.cursor_moved(None, viewport),
            WindowEvent::MouseInput { state, button, .. } => match (button, state) {
                (MouseButton::Left, ElementState::Pressed) => {
                    let table = graphics.renderer.sprites_mut();
                    graphics.demo.click(table, viewport);
                }
                (MouseButton::Left, ElementState::Released) => graphics.demo.release(),
                (MouseButton::Right, state) => {
                    let pressed = state == ElementState::Pressed;
                    graphics.demo.set_dragging(pressed, viewport);
                }
                _ => {}
            },
            WindowEvent::MouseWheel { delta, .. } => {
                let notches = match delta {
                    MouseScrollDelta::LineDelta(_, lines) => lines,
                    MouseScrollDelta::PixelDelta(pixels) => (pixels.y / PIXELS_PER_NOTCH) as f32,
                };
                graphics.demo.wheel(notches, viewport);
            }
            WindowEvent::Focused(false) => graphics.demo.release_all(),
            _ => {}
        }
    }

    fn bundle_loaded(&mut self, name: &str, result: Result<LoadedBundle, LoadError>) {
        // The game can go on without boot, if only to report on the main bundle.
        if name == BOOT_BUNDLE {
            self.load(MAIN_BUNDLE, self.options.delay_ms);
        }
        let Some(graphics) = &mut self.graphics else {
            return;
        };
        let bundle = match result {
            Ok(bundle) => bundle,
            Err(error) => {
                tracing::error!(name, %error, "failed to load bundle");
                return;
            }
        };
        if let Err(error) = graphics.renderer.add_bundle(bundle) {
            tracing::error!(name, %error, "failed to upload bundle");
            return;
        }
        tracing::info!(name, "bundle ready");
        if name == MAIN_BUNDLE {
            let table = graphics.renderer.sprites_mut();
            match self.options.haunt {
                Some(number) => {
                    graphics
                        .demo
                        .start_haunt(table, number, self.options.players.unwrap_or(3));
                }
                None => graphics.demo.start(table),
            }
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let window = match Self::create_window(event_loop) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                tracing::error!(%error, "startup failed");
                event_loop.exit();
                return;
            }
        };
        self.window = Some(window.clone());

        // wgpu setup is async, so the renderer arrives later as a user event.
        let proxy = self.proxy.clone();
        let force_gl = self.options.force_gl;
        spawn_local(async move {
            let result = Box::new(Renderer::new(window, force_gl).await);
            if proxy.send_event(UserEvent::RendererReady(result)).is_err() {
                tracing::warn!("event loop closed before the renderer was ready");
            }
        });
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::RendererReady(result) => {
                let mut renderer = match *result {
                    Ok(renderer) => renderer,
                    Err(error) => {
                        tracing::error!(%error, "renderer setup failed");
                        event_loop.exit();
                        return;
                    }
                };
                // Any resize that happened during setup was missed.
                if let Some(window) = &self.window {
                    renderer.resize(window.inner_size());
                    window.request_redraw();
                }
                let seed = (js_sys::Math::random() * u64::MAX as f64) as u64;
                let demo = match Demo::new(renderer.sprites_mut(), seed) {
                    Ok(demo) => demo,
                    Err(error) => {
                        tracing::error!(%error, "bad game data");
                        event_loop.exit();
                        return;
                    }
                };
                self.graphics = Some(Graphics {
                    renderer,
                    demo,
                    last_frame: now(),
                });
                self.load(BOOT_BUNDLE, 0);
            }
            UserEvent::BundleLoaded { name, result } => self.bundle_loaded(name, result),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                tracing::trace!(width = size.width, height = size.height, "resized");
                if let Some(graphics) = &mut self.graphics {
                    graphics.renderer.resize(size);
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                if let (Some(graphics), Some(window)) = (&mut self.graphics, &self.window) {
                    if !graphics.draw() {
                        tracing::trace!("surface reconfigured");
                    }
                    // Animate: the browser paces this to the display.
                    window.request_redraw();
                }
            }
            event => self.input(event),
        }
    }
}
