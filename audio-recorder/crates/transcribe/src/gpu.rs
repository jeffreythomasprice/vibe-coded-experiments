use std::path::Path;

use whisper_rs::whisper_rs_sys as sys;

use crate::whisper::WhisperFailure;

const OVERHEAD: u64 = 512 << 20;

/// Free memory on the GPU whisper.cpp would pick, or `None` without one.
fn free_memory() -> Option<u64> {
    // SAFETY: indices are below the device count and the out pointers are valid locals.
    unsafe {
        let device = (0..sys::ggml_backend_dev_count()).map(|i| sys::ggml_backend_dev_get(i)).find(|&device| {
            let kind = sys::ggml_backend_dev_type(device);
            kind == sys::ggml_backend_dev_type_GGML_BACKEND_DEVICE_TYPE_GPU
                || kind == sys::ggml_backend_dev_type_GGML_BACKEND_DEVICE_TYPE_IGPU
        })?;
        let (mut free, mut total) = (0usize, 0usize);
        sys::ggml_backend_dev_memory(device, &mut free, &mut total);
        Some(free as u64)
    }
}

fn needed_for(model_bytes: u64) -> u64 {
    model_bytes + model_bytes / 4 + OVERHEAD
}

/// whisper.cpp ignores a failed GPU allocation and then aborts the process, so check first.
pub(crate) fn ensure_room_for(model: &Path) -> Result<(), WhisperFailure> {
    let (Ok(metadata), Some(free)) = (model.metadata(), free_memory()) else { return Ok(()) };
    let needed = needed_for(metadata.len());
    if free < needed {
        return Err(WhisperFailure::InsufficientMemory { needed, free });
    }
    Ok(())
}
