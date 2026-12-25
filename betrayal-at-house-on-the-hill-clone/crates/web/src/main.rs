//! Browser entry point.

/// Our crates log everything; third-party crates (including `log` users) only warnings.
/// Add new workspace crates here.
#[cfg(target_arch = "wasm32")]
const LOG_FILTER: &str = "warn,atlas=trace,camera=trace,cards=trace,data=trace,game=trace,house=trace,mobs=trace,protocol=trace,client=trace,rooms=trace,rules=trace,server=trace,stats=trace,web=trace";

#[cfg(target_arch = "wasm32")]
fn main() {
    use game::app::{App, UserEvent};
    use tracing_subscriber::prelude::*;
    use winit::event_loop::EventLoop;
    use winit::platform::web::EventLoopExtWebSys;

    console_error_panic_hook::set_once();
    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new(LOG_FILTER))
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                // The default timer panics on wasm.
                .without_time()
                .with_writer(tracing_web::MakeWebConsoleWriter::new()),
        )
        .init();
    tracing::info!("starting");

    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(error) => {
            tracing::error!(%error, "failed to create the event loop");
            return;
        }
    };
    let app = App::new(event_loop.create_proxy());
    event_loop.spawn_app(app);
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    tracing::error!("this is the browser app; run it with `trunk serve --open`");
}
