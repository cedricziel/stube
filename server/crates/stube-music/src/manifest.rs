//! Music's manifest (music design D2).

use stube_sdk::{Capability, Manifest};

/// The manifest Music hands to the server.
///
/// Capabilities and protocols are declared by the group that first uses them (music design
/// D2, amended): a declared capability the server does not provide aborts startup, and a
/// protocol in the manifest is advertised in discovery and the household Apps admin, so
/// `search` joins with the server's provider and `opensubsonic` with D9's routes.
#[must_use]
pub fn manifest() -> Manifest {
    Manifest::new(crate::MODULE_ID, env!("CARGO_PKG_VERSION"))
        .contract("^1.46")
        .capabilities(&[
            Capability::Db,
            Capability::Blobs,
            Capability::Authz,
            Capability::Events,
            Capability::Jobs,
            Capability::Mcp,
            Capability::Scratch,
            Capability::Search,
        ])
        .content_reads(&["files/file"])
        .default_enabled(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declares_capabilities_and_protocols() {
        let manifest = manifest();

        assert_eq!(manifest.id, "music");
        assert_eq!(manifest.contract, "^1.46");
        assert!(manifest.default_enabled);
        assert!(
            manifest.requires.is_empty(),
            "Music learns from events only"
        );
        assert_eq!(
            manifest.capabilities,
            [
                Capability::Db,
                Capability::Blobs,
                Capability::Authz,
                Capability::Events,
                Capability::Jobs,
                Capability::Mcp,
                Capability::Scratch,
                Capability::Search,
            ]
        );
        assert_eq!(
            manifest.protocols, [""; 0],
            "a protocol is advertised only once served"
        );
        assert_eq!(manifest.content_reads, ["files/file"]);

        let compatibility = stube_sdk::semver::VersionReq::parse(manifest.contract).unwrap();
        assert!(!compatibility.matches(&stube_sdk::semver::Version::new(1, 45, 99)));
        assert!(compatibility.matches(&stube_sdk::semver::Version::new(1, 46, 0)));

        let mut registry = stube_sdk::Registry::default();
        registry
            .register(Box::new(crate::Music::default()))
            .unwrap();
    }
}
