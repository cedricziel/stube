//! The web module contract version (client-architecture design D4), mirrored from `@stube/sdk`.

/// The version of the web module contract the server's shell and bundle checks implement. It
/// equals `CONTRACT_VERSION` in `web/packages/sdk/src/index.ts`; a test keeps the two in step.
pub const WEB_CONTRACT_VERSION: &str = "1.0.0";

#[cfg(test)]
mod tests {
    use super::WEB_CONTRACT_VERSION;

    #[test]
    fn matches_sdk_package_version() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../web/packages/sdk/src/index.ts"
        );
        let source = std::fs::read_to_string(path).unwrap();
        let declaration = source
            .lines()
            .find_map(|line| line.strip_prefix("export const CONTRACT_VERSION = \""))
            .and_then(|rest| rest.strip_suffix("\";"))
            .unwrap_or_else(|| panic!("{path} declares no CONTRACT_VERSION"));
        assert_eq!(declaration, WEB_CONTRACT_VERSION);
    }
}
