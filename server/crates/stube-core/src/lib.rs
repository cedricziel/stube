//! The thin core of Stube: the module contract and the registry that holds modules.

mod module;
mod registry;

pub use module::{Manifest, Module};
pub use registry::{Registry, RegistryError};
