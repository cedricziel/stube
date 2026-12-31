//! The WIT documents of this package, parsed together so a syntax or version mistake in
//! any of them fails the build. Each domain embeds the document it owns; this module
//! only collects them for the tests.

/// Every WIT document of `stube:core`, by name.
const DOCUMENTS: &[(&str, &str)] = &[
    ("actions", include_str!("../wit/actions.wit")),
    ("activity", include_str!("../wit/activity.wit")),
    ("authz", include_str!("../wit/authz.wit")),
    ("blobs", include_str!("../wit/blobs.wit")),
    ("content", include_str!("../wit/content.wit")),
    ("dates", include_str!("../wit/dates.wit")),
    ("events", include_str!("../wit/events.wit")),
    ("http-outbound", include_str!("../wit/http-outbound.wit")),
    ("manifest", include_str!("../wit/manifest.wit")),
    ("mcp", include_str!("../wit/mcp.wit")),
    ("module", include_str!("../wit/module.wit")),
    ("notify", include_str!("../wit/notify.wit")),
    ("records", include_str!("../wit/records.wit")),
    ("scratch", include_str!("../wit/scratch.wit")),
    ("search", include_str!("../wit/search.wit")),
    ("server-folders", include_str!("../wit/server-folders.wit")),
    ("thumbnails", include_str!("../wit/thumbnails.wit")),
    (
        "workflow-authority",
        include_str!("../wit/workflow-authority.wit"),
    ),
];

/// Parses one document. The documents use each other's interfaces across files, so only
/// those that declare everything they use are parsed here; every document's package line
/// is checked in [`tests::package_version_matches_contract_version`].
fn parse(name: &str, source: &str) -> (wit_parser::Resolve, wit_parser::PackageId) {
    let mut resolve = wit_parser::Resolve::default();
    let id = resolve
        .push_str(format!("{name}.wit"), source)
        .unwrap_or_else(|error| panic!("the `{name}` WIT document does not parse: {error:#}"));
    (resolve, id)
}

/// The interface names one document declares.
fn interfaces(resolve: &wit_parser::Resolve, package: wit_parser::PackageId) -> Vec<String> {
    resolve.packages[package]
        .interfaces
        .iter()
        .filter_map(|(_, interface)| resolve.interfaces[*interface].name.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use wit_parser::{Type, TypeDefKind};

    #[test]
    fn search_and_activity_wit_parses() {
        for (name, expected) in [
            (
                "search",
                &[
                    "search-types",
                    "search",
                    "search-documents",
                    "search-summaries",
                ][..],
            ),
            ("activity", &["activity-types", "activity"][..]),
        ] {
            let (_, source) = DOCUMENTS
                .iter()
                .find(|(document, _)| *document == name)
                .copied()
                .unwrap();
            let (resolve, package) = parse(name, source);
            let interfaces = interfaces(&resolve, package);
            for interface in expected {
                assert!(
                    interfaces.iter().any(|declared| declared == interface),
                    "`{name}` lacks `{interface}`: {interfaces:?}"
                );
            }
        }
    }

    #[test]
    fn scratch_wit_parses() {
        // `scratch.wit` imports WASI streams; the parser needs that package present.
        const WASI_IO: &str = "package wasi:io@0.2.0;\n\
            interface streams { resource input-stream; resource output-stream; }";
        let (_, source) = DOCUMENTS
            .iter()
            .find(|(document, _)| *document == "scratch")
            .copied()
            .unwrap();
        let mut resolve = wit_parser::Resolve::default();
        resolve.push_str("wasi-io.wit", WASI_IO).unwrap();
        let package = resolve.push_str("scratch.wit", source).unwrap();
        let interfaces = interfaces(&resolve, package);
        for interface in ["scratch-types", "scratch"] {
            assert!(
                interfaces.iter().any(|declared| declared == interface),
                "`scratch` lacks `{interface}`: {interfaces:?}"
            );
        }
    }

    #[test]
    fn notify_wit_declares_the_send_import() {
        let (_, source) = DOCUMENTS
            .iter()
            .find(|(document, _)| *document == "notify")
            .copied()
            .unwrap();
        let (resolve, package) = parse("notify", source);
        let interfaces = interfaces(&resolve, package);
        for interface in ["notify-types", "notify"] {
            assert!(interfaces.iter().any(|declared| declared == interface));
        }
    }

    #[test]
    fn http_outbound_wit_declares_check_and_send() {
        let (_, source) = DOCUMENTS
            .iter()
            .find(|(document, _)| *document == "http-outbound")
            .copied()
            .expect("`http-outbound` WIT document");
        let (resolve, package) = parse("http-outbound", source);
        let interfaces = interfaces(&resolve, package);
        for interface in ["http-outbound-types", "http-outbound"] {
            assert!(
                interfaces.iter().any(|declared| declared == interface),
                "`http-outbound` lacks `{interface}`: {interfaces:?}"
            );
        }
        assert!(source.contains("check: func(url: string) -> result<_, egress-error>;"));
        assert!(source.contains(
            "send: func(request: outbound-request) -> result<outbound-response, egress-error>;"
        ));

        let types = resolve.packages[package]
            .interfaces
            .values()
            .map(|id| &resolve.interfaces[*id])
            .find(|interface| interface.name.as_deref() == Some("http-outbound-types"))
            .expect("`http-outbound-types` interface");
        let TypeDefKind::Record(response) = &resolve.types[types.types["outbound-response"]].kind
        else {
            panic!("outbound-response must be a record");
        };
        assert!(
            response
                .fields
                .iter()
                .any(|field| field.name == "host" && field.ty == Type::String),
            "outbound-response must carry the answering host"
        );
        let TypeDefKind::Enum(reasons) = &resolve.types[types.types["egress-reason"]].kind else {
            panic!("egress-reason must be an enum");
        };
        assert!(
            reasons.cases.iter().any(|case| case.name == "invalid"),
            "egress-reason must have invalid"
        );
    }

    #[test]
    fn dates_wit_declares_the_import_and_the_export() {
        let (_, source) = DOCUMENTS
            .iter()
            .find(|(document, _)| *document == "dates")
            .copied()
            .unwrap();
        let (resolve, package) = parse("dates", source);
        let interfaces = interfaces(&resolve, package);
        assert_eq!(interfaces, ["dates-types", "dates", "date-source"]);
    }

    #[test]
    fn event_handler_wit_carries_opaque_delivery_scope() {
        let (_, source) = DOCUMENTS
            .iter()
            .find(|(document, _)| *document == "events")
            .copied()
            .unwrap();
        let (resolve, package) = parse("events", source);
        let interfaces = interfaces(&resolve, package);
        assert!(interfaces.iter().any(|name| name == "event-handler"));
        assert!(source.contains("resource tx-scope;"));
        assert!(source.contains("tx-scope: borrow<tx-scope>"));
    }

    #[test]
    fn worker_context_hook_is_in_the_module_wit_contract() {
        let (_, source) = DOCUMENTS
            .iter()
            .find(|(name, _)| *name == "module")
            .copied()
            .unwrap();
        let (resolve, package) = parse("module", source);
        assert!(
            interfaces(&resolve, package)
                .iter()
                .any(|name| name == "module-lifecycle")
        );
        assert!(source.contains(
            "worker-context-ready: func(ctx: own<module-context>) -> result<_, string>;"
        ));
    }

    #[test]
    fn records_wit_declares_comparison_source_string_ids() {
        let (_, source) = DOCUMENTS
            .iter()
            .find(|(document, _)| *document == "records")
            .copied()
            .unwrap();
        let (resolve, package) = parse("records", source);
        let interface = resolve.packages[package]
            .interfaces
            .values()
            .map(|id| &resolve.interfaces[*id])
            .find(|interface| interface.name.as_deref() == Some("records"))
            .expect("`records` interface");
        let TypeDefKind::Record(record) = &resolve.types[interface.types["comparison-source"]].kind
        else {
            panic!("comparison-source must be a record");
        };
        assert_eq!(record.fields.len(), 4);
        let mut fields = Vec::new();
        for field in &record.fields {
            assert_eq!(
                field.ty,
                Type::String,
                "comparison-source field `{}` must be a string ID",
                field.name
            );
            fields.push(field.name.as_str());
        }
        fields.sort_unstable();
        assert_eq!(fields, ["collection", "minimum", "row", "stock"]);
    }

    #[test]
    fn package_version_matches_contract_version() {
        let line = format!("package stube:core@{};", crate::MODULE_CONTRACT_VERSION);
        for (name, source) in DOCUMENTS {
            assert!(
                source.lines().any(|candidate| candidate == line),
                "`{name}` does not carry `{line}`"
            );
        }
        // The parsed documents report the same version in their package name.
        for name in ["actions", "search", "activity", "records"] {
            let (_, source) = DOCUMENTS
                .iter()
                .find(|(document, _)| *document == name)
                .copied()
                .unwrap();
            let (resolve, package) = parse(name, source);
            let version = resolve.packages[package]
                .name
                .version
                .clone()
                .expect("a WIT package version");
            assert_eq!(
                semver::Version::new(version.major, version.minor, version.patch),
                crate::MODULE_CONTRACT_VERSION,
                "`{name}` is not at the module contract version"
            );
        }
    }
}
