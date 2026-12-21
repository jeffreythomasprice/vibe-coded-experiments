//! Window and event handling.

use std::sync::Arc;

use wasm_bindgen::JsCast;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::platform::web::WindowAttributesExtWebSys;
use winit::window::{Window, WindowId};

use crate::renderer::{Renderer, RendererError};

const CANVAS_ID: &str = "canvas";

/// Events the app sends to itself.
pub enum UserEvent {
    RendererReady(Result<Renderer, RendererError>),
}

#[derive(Debug, thiserror::Error)]
enum AppError {
    #[error("the page has no <canvas id=\"{CANVAS_ID}\">")]
    MissingCanvas,
    #[error("failed to create the window: {0}")]
    CreateWindow(#[from] winit::error::OsError),
}

pub struct App {
    proxy: EventLoopProxy<UserEvent>,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
}

impl App {
    pub fn new(proxy: EventLoopProxy<UserEvent>) -> Self {
        Self {
            proxy,
            window: None,
            renderer: None,
        }
    }

    fn create_window(event_loop: &ActiveEventLoop) -> Result<Window, AppError> {
        let canvas = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id(CANVAS_ID))
            .and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok())
            .ok_or(AppError::MissingCanvas)?;
        let attributes = Window::default_attributes().with_canvas(Some(canvas));
        Ok(event_loop.create_window(attributes)?)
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
        wasm_bindgen_futures::spawn_local(async move {
            let result = Renderer::new(window).await;
            if proxy.send_event(UserEvent::RendererReady(result)).is_err() {
                tracing::warn!("event loop closed before the renderer was ready");
            }
        });
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::RendererReady(Ok(mut renderer)) => {
                // Any resize that happened during setup was missed.
                if let Some(window) = &self.window {
                    renderer.resize(window.inner_size());
                    window.request_redraw();
                }
                self.renderer = Some(renderer);
            }
            UserEvent::RendererReady(Err(error)) => {
                tracing::error!(%error, "renderer setup failed");
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                tracing::trace!(width = size.width, height = size.height, "resized");
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(size);
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                if let (Some(renderer), Some(window)) = (&mut self.renderer, &self.window)
                    && !renderer.render()
                {
                    window.request_redraw();
                }
            }
            _ => {}
        }
    }
}
