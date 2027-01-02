//! A database with the tables of the core and of every built-in module.

use stube_db::migrate::{MigrationSource, migrate};
use stube_sdk::Module;

fn module_sources() -> Vec<MigrationSource> {
    let modules: Vec<Box<dyn Module>> = vec![
        #[cfg(feature = "calendar")]
        Box::new(stube_calendar::Calendar::default()),
        #[cfg(feature = "contacts")]
        Box::new(stube_contacts::Contacts::default()),
        #[cfg(feature = "files")]
        Box::new(stube_files::Files::default()),
        #[cfg(feature = "music")]
        Box::new(stube_music::Music::default()),
        #[cfg(feature = "photos")]
        Box::new(stube_photos::Photos::with_intelligence(
            stube_photos::reading::Reading::build,
        )),
        #[cfg(feature = "tables")]
        Box::new(stube_tables::Tables::default()),
        #[cfg(feature = "tasks")]
        Box::new(stube_tasks::Tasks::default()),
        #[cfg(feature = "workflows")]
        Box::new(stube_workflows::Workflows::default()),
    ];
    modules
        .iter()
        .map(|module| MigrationSource::module(module.manifest().id, module.migrations()))
        .collect()
}

pub(crate) async fn migrate_full_schema(db: &stube_db::Db) {
    let mut sources = vec![
        stube_db::core_migrations(),
        stube_identity::migrations(),
        stube_web::migrations(),
        stube_authz::migrations(),
        stube_jobs::migrations(),
        stube_search::migrations(),
        stube_gateway::migrations(),
        stube_blobs::migrations(),
        stube_thumbnails::migrations(),
        stube_mcp::migrations(),
        stube_notify::migrations(),
        stube_tags::migrations(),
    ];
    sources.extend(module_sources());
    migrate(db, &sources).await.unwrap();
}
