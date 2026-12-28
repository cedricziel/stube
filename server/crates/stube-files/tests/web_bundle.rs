//! The Files web UI is contributed as a `WebBundle` (files task 28.4).

use stube_sdk::contributions::collect;
use stube_sdk::jobs::{JobKind, RecurringJob};
use stube_sdk::web::WebBundle;
use stube_sdk::{
    Capability, Contributions, Manifest, Module, ModuleError, ModulesConfig, Registry, Validators,
};

/// The core pseudo-module, for the built-in authorization types.
struct Core;

impl Module for Core {
    fn manifest(&self) -> Manifest {
        Manifest::new(stube_sdk::CORE_ID, "0.1.0").contract("^1")
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        for def in stube_authz::builtins::builtins() {
            contributions.add(def);
        }
        Ok(())
    }
}

#[test]
fn contributes_the_files_web_bundle() {
    let mut registry = Registry::default();
    registry.provide(Capability::Db);
    registry.provide(Capability::Authz);
    registry.provide(Capability::Blobs);
    registry.provide(Capability::Events);
    registry.provide(Capability::Jobs);
    registry.provide(Capability::Search);
    registry.provide(Capability::Mcp);
    registry.provide(Capability::Scratch);
    registry.provide(Capability::Thumbnails);
    registry.provide(Capability::Notify);
    registry.register_core(Box::new(Core)).unwrap();
    registry
        .register(Box::new(stube_files::Files::default()))
        .unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();

    let mut validators = Validators::new();
    stube_gateway::register_validators(&mut validators);
    stube_authz::validator::AuthzTypeValidator::register(&mut validators).unwrap();
    stube_web::WebBundleValidator::register(&mut validators).unwrap();
    validators
        .register::<stube_sdk::mcp::ToolSpec>(Box::new(stube_mcp::validate::ToolValidator))
        .unwrap();
    validators
        .register::<stube_sdk::mcp::ResourceSpec>(Box::new(stube_mcp::validate::ResourceValidator))
        .unwrap();
    let collected = collect(&order, &validators).unwrap();

    let bundles: Vec<_> = collected.contributions.get::<WebBundle>().collect();
    assert_eq!(bundles.len(), 1, "Files contributes exactly one bundle");
    let (module, bundle) = bundles[0];
    assert_eq!(module, "files");

    // Without `make web` there is no build to embed, so Cargo stores the documented
    // placeholder instead (client-architecture design D5) and CI stays Node-free.
    if !bundle.meta.built {
        assert_eq!(bundle.module, "stube-files/web/dist");
        assert!(bundle.files.is_empty());
        return;
    }

    assert_eq!(bundle.module, "files");
    assert!(!bundle.files.is_empty(), "the build has files");
    assert!(
        bundle.file(bundle.meta.entry).is_some(),
        "the entry `{}` is embedded",
        bundle.meta.entry
    );
}

#[test]
fn contributes_the_purge_and_retention_jobs() {
    let mut registry = Registry::default();
    registry.provide(Capability::Db);
    registry.provide(Capability::Authz);
    registry.provide(Capability::Blobs);
    registry.provide(Capability::Events);
    registry.provide(Capability::Jobs);
    registry.provide(Capability::Search);
    registry.provide(Capability::Mcp);
    registry.provide(Capability::Scratch);
    registry.provide(Capability::Thumbnails);
    registry.provide(Capability::Notify);
    registry.register_core(Box::new(Core)).unwrap();
    registry
        .register(Box::new(stube_files::Files::default()))
        .unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let mut validators = Validators::new();
    stube_gateway::register_validators(&mut validators);
    stube_authz::validator::AuthzTypeValidator::register(&mut validators).unwrap();
    stube_web::WebBundleValidator::register(&mut validators).unwrap();
    validators
        .register::<stube_sdk::mcp::ToolSpec>(Box::new(stube_mcp::validate::ToolValidator))
        .unwrap();
    validators
        .register::<stube_sdk::mcp::ResourceSpec>(Box::new(stube_mcp::validate::ResourceValidator))
        .unwrap();
    let collected = collect(&order, &validators).unwrap();

    let kinds: Vec<(&str, &str)> = collected
        .contributions
        .get::<JobKind>()
        .map(|(module, kind)| (module, kind.kind.as_str()))
        .collect();
    assert!(kinds.contains(&("files", stube_files::purge::PURGE_KIND)));
    assert!(kinds.contains(&("files", stube_files::purge::RETENTION_KIND)));

    let recurring: Vec<_> = collected
        .contributions
        .get::<RecurringJob>()
        .filter(|(_, job)| job.kind == stube_files::purge::RETENTION_KIND)
        .collect();
    assert_eq!(recurring.len(), 1, "one retention schedule");
    let (module, job) = recurring[0];
    assert_eq!(module, "files");
    assert!(job.per_household, "the schedule fans out per household");
    assert_eq!(job.payload, "{}");
    assert_eq!(job.cron, "0 3 * * *");

    // Reading scans is on by default: its schedule comes with the erasing.
    let scans = collected
        .contributions
        .get::<RecurringJob>()
        .find(|(_, job)| job.kind == stube_files::scan_job::JOB)
        .expect("scans are read on a schedule");
    assert!(scans.1.per_household);
    assert_eq!(scans.1.cron, "*/1 * * * *");
}
