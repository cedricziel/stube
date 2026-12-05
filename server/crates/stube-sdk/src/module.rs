use serde::Serialize;

/// Static description of a module, published in the server's discovery document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Manifest {
    /// Stable identifier, also the `<module>` segment of global IDs.
    pub id: &'static str,
    /// Module version, reported verbatim to clients.
    pub version: &'static str,
}

/// The contract every module implements. It grows through `OpenSpec` changes and must
/// stay expressible as a WIT interface.
pub trait Module: Send + Sync {
    /// Describes this module for discovery.
    fn manifest(&self) -> Manifest;
}
