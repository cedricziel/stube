//! The one place that opens an ONNX Runtime session.

use std::path::Path;

use ort::session::Session;

/// Opens the model at `path` to compute with `threads` threads.
///
/// Without the number ONNX Runtime takes one thread per processor core of the machine, also
/// in a container that may use only two of them.
pub(crate) fn open(path: impl AsRef<Path>, threads: usize) -> ort::Result<Session> {
    Session::builder()?
        .with_intra_threads(threads)?
        .commit_from_file(path)
}
