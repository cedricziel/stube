//! Music's contributions pass the server's startup validation (music task 4.2): the
//! authorization types, the four object resolvers, the client surface and the settings
//! schema compile together with the core's built-ins and the Files types that
//! `track.source` names.

use std::collections::BTreeSet;

use stube_sdk::authz::AuthzTypeDef;
use stube_sdk::contributions::{Collected, collect};
use stube_sdk::jobs::JobKind;
use stube_sdk::settings::SettingsSchema;
use stube_sdk::surface::ClientSurface;
use stube_sdk::{
    Capability, Contributions, Manifest, Module, ModuleError, ModulesConfig, ObjectResolver,
    Registry, Validators,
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

/// Files' authorization types, which `music/track`'s `source` relation names.
struct FilesTypes;

impl Module for FilesTypes {
    fn manifest(&self) -> Manifest {
        Manifest::new("files", "0.1.0").contract("^1")
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        for def in stube_files::authz::types() {
            contributions.add(def);
        }
        for event_type in stube_files::events::event_types() {
            contributions.add(event_type);
        }
        contributions.add::<Box<dyn stube_sdk::snapshot::SnapshotSource>>(Box::new(
            stube_files::snapshot::FilesSnapshot,
        ));
        Ok(())
    }
}

#[test]
fn contributions_pass_startup_validation() {
    let mut registry = Registry::default();
    for capability in [
        Capability::Db,
        Capability::Blobs,
        Capability::Authz,
        Capability::Events,
        Capability::Jobs,
        Capability::Mcp,
        Capability::Scratch,
        Capability::Search,
    ] {
        registry.provide(capability);
    }
    registry.register_core(Box::new(Core)).unwrap();
    registry.register(Box::new(FilesTypes)).unwrap();
    registry
        .register(Box::new(stube_music::Music::default()))
        .unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();

    let mut validators = Validators::new();
    stube_gateway::register_validators(&mut validators);
    stube_authz::validator::AuthzTypeValidator::register(&mut validators).unwrap();
    validators
        .register::<stube_sdk::mcp::ToolSpec>(Box::new(stube_mcp::validate::ToolValidator))
        .unwrap();
    stube_web::WebBundleValidator::register(&mut validators).unwrap();
    let collected = collect(&order, &validators).unwrap();

    let types: Vec<&AuthzTypeDef> = collected
        .contributions
        .get::<AuthzTypeDef>()
        .filter(|(module, _)| *module == stube_music::MODULE_ID)
        .map(|(_, def)| def)
        .collect();
    assert_eq!(types.len(), 4, "Music contributes four types");

    let resolvers: Vec<_> = collected
        .contributions
        .get::<Box<dyn ObjectResolver>>()
        .filter(|(module, _)| *module == stube_music::MODULE_ID)
        .map(|(_, resolver)| resolver.object_type())
        .collect();
    assert_eq!(
        resolvers,
        [
            "music/track",
            "music/album",
            "music/artist",
            "music/playlist"
        ]
    );

    let surfaces: Vec<_> = collected
        .contributions
        .get::<ClientSurface>()
        .filter(|(module, _)| *module == stube_music::MODULE_ID)
        .collect();
    assert_eq!(surfaces.len(), 1, "Music contributes one surface");

    let (_, bundle) = collected
        .contributions
        .get::<stube_sdk::web::WebBundle>()
        .find(|(module, _)| *module == stube_music::MODULE_ID)
        .expect("Music contributes its web bundle");
    if bundle.meta.built {
        assert_eq!(bundle.module, "music");
        assert!(bundle.file(bundle.meta.entry).is_some());
    }

    let schemas: Vec<_> = collected
        .contributions
        .get::<SettingsSchema>()
        .filter(|(module, _)| *module == stube_music::MODULE_ID)
        .collect();
    assert_eq!(schemas.len(), 1, "Music contributes one settings schema");

    assert_music_jobs(&collected);

    assert_music_events(&collected);
    stube_jobs::subscriptions::Subscriptions::from_contributions(&collected.contributions).unwrap();
}

fn assert_music_events(collected: &Collected) {
    let event_types: Vec<_> = collected
        .contributions
        .get::<stube_sdk::events::EventType>()
        .filter(|(module, _)| *module == stube_music::MODULE_ID)
        .map(|(_, event_type)| event_type)
        .collect();
    assert_eq!(
        event_types.len(),
        13,
        "Music declares thirteen library events"
    );
    assert!(
        event_types
            .iter()
            .all(|event_type| event_type.client_visible
                && event_type.read_permission.as_deref() == Some("view")),
        "every library event is client-visible with `view`"
    );

    let subscribers: Vec<_> = collected
        .contributions
        .get::<stube_sdk::events::EventSubscriber>()
        .filter(|(module, _)| *module == stube_music::MODULE_ID)
        .map(|(_, subscriber)| subscriber)
        .collect();
    // `music.files`, `music.files-live`, `music.mounts` and the start of a catch-up when Music is
    // turned on.
    assert_eq!(subscribers.len(), 4);
    // Not in the lane of the files, where thousands of new songs would be ahead of it.
    assert!(subscribers.iter().any(|subscriber| {
        subscriber.name == "music.mounts"
            && subscriber.patterns == ["dev.stube.files.mount.updated"]
    }));
    assert!(
        subscribers
            .iter()
            .any(|subscriber| { subscriber.name == "music.files" && subscriber.backfill })
    );
    // One lane for files and folders keeps a rename behind the upload before it.
    assert!(subscribers.iter().any(|subscriber| {
        subscriber.name == "music.files-live"
            && !subscriber.backfill
            && subscriber
                .patterns
                .contains(&"dev.stube.files.folder.moved".into())
    }));
}

fn assert_music_jobs(collected: &Collected) {
    let jobs: Vec<_> = collected
        .contributions
        .get::<JobKind>()
        .filter(|(module, _)| *module == stube_music::MODULE_ID)
        .map(|(_, job)| job)
        .collect();
    let job_kinds: BTreeSet<_> = jobs.iter().map(|job| job.kind.as_str()).collect();
    assert_eq!(
        job_kinds,
        BTreeSet::from([
            stube_music::assemble::ALBUM_REFRESH_JOB,
            stube_music::artwork::ARTWORK_JOB,
            stube_music::index::INDEX_JOB,
            stube_music::library::RESCAN_JOB,
            "music.catch-up",
            "music.covers",
            "music.mounted",
        ]),
        "Music contributes its jobs"
    );
    assert!(
        jobs.iter()
            .filter(|job| !["music.catch-up", "music.covers", "music.mounted"]
                .contains(&job.kind.as_str()))
            .all(|job| job.queue == "media" && job.max_attempts == 5)
    );
    // Uploads do not wait for songs in mounted folders.
    assert!(
        jobs.iter()
            .any(|job| job.kind == "music.mounted" && job.queue == "music-mounted")
    );
    for (kind, lease) in [
        (
            stube_music::assemble::ALBUM_REFRESH_JOB,
            std::time::Duration::from_secs(300),
        ),
        (
            stube_music::artwork::ARTWORK_JOB,
            std::time::Duration::from_secs(120),
        ),
        (
            stube_music::index::INDEX_JOB,
            std::time::Duration::from_secs(300),
        ),
        (
            stube_music::library::RESCAN_JOB,
            std::time::Duration::from_secs(300),
        ),
    ] {
        assert!(
            jobs.iter()
                .any(|job| job.kind == kind && job.lease == lease)
        );
    }
}
