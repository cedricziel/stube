//! Dev-only support for the core's tests: the `demo` module the MCP host, the parity
//! runner and the module tests drive, the contexts that host a module's routes, and the
//! check of their answers against the `OpenAPI` document.

pub mod demo;
pub mod documented;
pub mod fake_files;
pub mod fakes;
pub mod media;
pub mod own_mounts;
