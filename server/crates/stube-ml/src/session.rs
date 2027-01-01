//! The one place that opens an ONNX Runtime session.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use ort::environment::Environment;
use ort::session::Session;

/// Kept for the whole process: `ort` refuses to build a second environment, even after the
/// first one is gone, and the worker closes idle sessions and opens them again.
static ENVIRONMENT: Mutex<Option<Environment>> = Mutex::new(None);

fn environment() -> ort::Result<Environment> {
    let mut shared = ENVIRONMENT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(environment) = &*shared {
        return Ok(environment.clone());
    }
    let environment = ort::init().build()?;
    *shared = Some(environment.clone());
    Ok(environment)
}

/// Opens the model at `path` to compute with `threads` threads.
///
/// Without the number ONNX Runtime takes one thread per processor core of the machine, also
/// in a container that may use only two of them.
pub(crate) fn open(path: impl AsRef<Path>, threads: usize) -> ort::Result<Session> {
    Session::builder(&environment()?)?
        .with_intra_threads(threads)?
        .commit_from_file(path)
}
