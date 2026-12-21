//! Window and event handling.

use std::sync::Arc;

use wasm_bindgen::JsCast;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::platform::web::WindowAttributesExtWebSys;
use winit::window::{Window, WindowId};

use crate::demo::Demo;
use crate::gfx::{Camera, DrawList, LoadedBundle, Renderer, RendererError};
use crate::loader::{LoadError, load_bundle};

const CANVAS_ID: &str = "canvas";
/// The small bundle with what the loading screen needs.
const BOOT_BUNDLE: &str = "boot";
const MAIN_BUNDLE: &str = "main";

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

struct Graphics {
    renderer: Renderer,
    demo: Demo,
}

impl Graphics {
    /// Returns `false` if nothing could be drawn yet.
    fn draw(&mut self) -> bool {
        let mut list = DrawList::new(self.renderer.sprites());
        self.demo.draw(&mut list, now());
        let quads = list.finish();
        let camera = Camera::fit(Demo::size(), self.renderer.viewport());
        self.renderer.render(&quads, &camera)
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
            graphics.demo.shuffle(graphics.renderer.sprites_mut());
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
                self.graphics = Some(Graphics { renderer, demo });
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
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(key),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                if let Some(graphics) = &mut self.graphics {
                    let table = graphics.renderer.sprites_mut();
                    match key {
                        KeyCode::KeyR => graphics.demo.shuffle(table),
                        KeyCode::ArrowLeft => graphics.demo.step(table, -1),
                        KeyCode::ArrowRight => graphics.demo.step(table, 1),
                        KeyCode::Space => graphics.demo.regenerate(table),
                        _ => {}
                    }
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
            _ => {}
        }
    }
}
