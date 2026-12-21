//! Downloads atlas bundles.

use std::fmt::Debug;

use atlas::BundleManifest;
use js_sys::Promise;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Blob, ColorSpaceConversion, ImageBitmap, ImageBitmapOptions, PremultiplyAlpha, Response, Window,
};

use crate::gfx::LoadedBundle;

/// Where Trunk puts the packed atlases, relative to the page.
const ATLAS_DIR: &str = "atlas";

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("there is no browser window")]
    NoWindow,
    #[error("{url}: HTTP status {status}")]
    Status { url: String, status: u16 },
    #[error("{url}: {message}")]
    Browser { url: String, message: String },
    #[error("{url}: bad manifest: {source}")]
    Manifest {
        url: String,
        source: serde_json::Error,
    },
}

fn browser_error(url: &str) -> impl Fn(JsValue) -> LoadError {
    move |value| LoadError::Browser {
        url: url.to_owned(),
        message: describe(&value),
    }
}

fn describe(value: &impl Debug) -> String {
    format!("{value:?}")
}

async fn finish<T: JsCast>(url: &str, promise: Promise) -> Result<T, LoadError> {
    JsFuture::from(promise)
        .await
        .map_err(browser_error(url))?
        .dyn_into()
        .map_err(browser_error(url))
}

async fn fetch(window: &Window, url: &str) -> Result<Response, LoadError> {
    let response: Response = finish(url, window.fetch_with_str(url)).await?;
    if !response.ok() {
        return Err(LoadError::Status {
            url: url.to_owned(),
            status: response.status(),
        });
    }
    Ok(response)
}

async fn load_image(window: &Window, url: &str) -> Result<ImageBitmap, LoadError> {
    let response = fetch(window, url).await?;
    let blob: Blob = finish(url, response.blob().map_err(browser_error(url))?).await?;
    // The bytes of the file, exactly.
    let options = ImageBitmapOptions::new();
    options.set_premultiply_alpha(PremultiplyAlpha::None);
    options.set_color_space_conversion(ColorSpaceConversion::None);
    let promise = window
        .create_image_bitmap_with_blob_and_image_bitmap_options(&blob, &options)
        .map_err(browser_error(url))?;
    finish(url, promise).await
}

/// Downloads a bundle's manifest and pages.
pub async fn load_bundle(name: &str) -> Result<LoadedBundle, LoadError> {
    let window = web_sys::window().ok_or(LoadError::NoWindow)?;
    let url = format!("{ATLAS_DIR}/{name}.json");
    let response = fetch(&window, &url).await?;
    let text = JsFuture::from(response.text().map_err(browser_error(&url))?)
        .await
        .map_err(browser_error(&url))?
        .as_string()
        .unwrap_or_default();
    let manifest: BundleManifest =
        serde_json::from_str(&text).map_err(|source| LoadError::Manifest { url, source })?;

    let mut images = Vec::with_capacity(manifest.pages.len());
    for page in &manifest.pages {
        images.push(load_image(&window, &format!("{ATLAS_DIR}/{}", page.file)).await?);
    }
    tracing::debug!(name, pages = images.len(), "downloaded bundle");
    Ok(LoadedBundle { manifest, images })
}
