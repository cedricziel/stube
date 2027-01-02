//! The Files module (files design D1): spaces, folders and files over REST, MCP, `WebDAV`
//! and the web desktop. The web UI lives in `web/`.

pub mod added_folders;
pub mod archive;
pub mod authz;
pub mod changes;
pub mod config;
pub mod content_text;
pub mod copy;
pub mod dav;
mod describe;
mod document_text;
pub mod download;
pub mod events;
pub mod external;
mod file_id;
pub mod folders;
mod history;
pub mod items;
mod jobs;
mod link_download;
mod mcp;
pub mod missing;
mod mount_tools;
pub mod mounts;
pub mod names;
pub mod nodes;
pub mod note_index;
pub mod note_links;
pub mod note_marks;
pub mod note_move;
pub mod note_rename;
pub mod note_tags;
pub mod notebooks;
mod notices;
mod offered;
pub mod page_reader;
pub mod paperwork;
mod path_ids;
pub mod pdf_text;
pub mod place_recovery;
pub mod purge;
pub mod resolvers;
mod root_look;
pub mod scan;
pub mod scan_job;
pub mod scan_text;
pub mod search;
pub mod settings;
pub mod snapshot;
pub mod spaces;
pub mod subtree;
mod sync_pairings;
mod sync_report;
mod thumbnail;
pub mod trash;
pub mod tree;
pub mod uploads;
mod versions;
pub mod watch;

use std::sync::Arc;

use stube_sdk::events::EventSubscriber;
use stube_sdk::jobs::{JobKind, RecurringJob};
use stube_sdk::snapshot::SnapshotSource;
use stube_sdk::surface::{AppEntry, ClientSurface, NavEntry};
use stube_sdk::{
    BoxFuture, Capability, Contributions, Manifest, Migration, Module, ModuleCtx, ModuleError,
    ObjectResolver,
};

pub use config::FilesConfig;

/// The module id, also the `<module>` segment of the global IDs Files mints.
pub const MODULE_ID: &str = "files";

/// The migrations of schema `m_files` (files design D2).
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "files",
        sql: include_str!("../migrations/0001_files.sql"),
    },
    Migration {
        version: 2,
        name: "mount_scan_lease",
        sql: include_str!("../migrations/0002_mount_scan_lease.sql"),
    },
    Migration {
        version: 3,
        name: "mount_removal_plan",
        sql: include_str!("../migrations/0003_mount_removal_plan.sql"),
    },
    Migration {
        version: 4,
        name: "copy_nodes",
        sql: include_str!("../migrations/0004_copy_nodes.sql"),
    },
    Migration {
        version: 5,
        name: "copy_scope",
        sql: include_str!("../migrations/0005_copy_scope.sql"),
    },
    Migration {
        version: 6,
        name: "content_modified_at",
        sql: include_str!("../migrations/0006_content_modified_at.sql"),
    },
    Migration {
        version: 7,
        name: "exclusive_dav_locks",
        sql: include_str!("../migrations/0007_exclusive_dav_locks.sql"),
    },
    Migration {
        version: 8,
        name: "previous_versions",
        sql: include_str!("../migrations/0008_previous_versions.sql"),
    },
    Migration {
        version: 9,
        name: "guarded_pending",
        sql: include_str!("../migrations/0009_guarded_pending.sql"),
    },
    Migration {
        version: 10,
        name: "link_budgets",
        sql: include_str!("../migrations/0010_link_budgets.sql"),
    },
    Migration {
        version: 11,
        name: "version_floor",
        sql: include_str!("../migrations/0011_version_floor.sql"),
    },
    Migration {
        version: 12,
        name: "sync_reports",
        sql: include_str!("../migrations/0012_sync_reports.sql"),
    },
    Migration {
        version: 13,
        name: "content_text",
        sql: include_str!("../migrations/0013_content_text.sql"),
    },
    Migration {
        version: 14,
        name: "sync_pairings",
        sql: include_str!("../migrations/0014_sync_pairings.sql"),
    },
    Migration {
        version: 15,
        name: "scan_text",
        sql: include_str!("../migrations/0015_scan_text.sql"),
    },
    Migration {
        version: 16,
        name: "note_versions",
        sql: include_str!("../migrations/0016_note_versions.sql"),
    },
    Migration {
        version: 17,
        name: "written_by",
        sql: include_str!("../migrations/0017_written_by.sql"),
    },
    Migration {
        version: 18,
        name: "link_uploads",
        sql: include_str!("../migrations/0018_link_uploads.sql"),
    },
    Migration {
        version: 19,
        name: "notebooks",
        sql: include_str!("../migrations/0019_notebooks.sql"),
    },
    Migration {
        version: 20,
        name: "note_marks",
        sql: include_str!("../migrations/0020_note_marks.sql"),
    },
    Migration {
        version: 21,
        name: "natural_names",
        sql: include_str!("../migrations/0021_natural_names.sql"),
    },
    Migration {
        version: 22,
        name: "paperwork",
        sql: include_str!("../migrations/0022_paperwork.sql"),
    },
    Migration {
        version: 23,
        name: "note_addresses",
        sql: include_str!("../migrations/0023_note_addresses.sql"),
    },
    Migration {
        version: 24,
        name: "copy_skipped",
        sql: include_str!("../migrations/0024_copy_skipped.sql"),
    },
    Migration {
        version: 25,
        name: "background_reading",
        sql: include_str!("../migrations/0025_background_reading.sql"),
    },
    Migration {
        version: 26,
        name: "missing_nodes",
        sql: include_str!("../migrations/0026_missing_nodes.sql"),
    },
    Migration {
        version: 27,
        name: "nodes_parent",
        sql: include_str!("../migrations/0027_nodes_parent.sql"),
    },
];

/// The Files module.
#[derive(Debug, Default, Clone)]
pub struct Files {
    /// This host's context, which the handlers contributed to the host read.
    context: jobs::Slot,
    /// The PDFs read, by status, for `stube_files_pdf_text_total`.
    pdf_counts: pdf_text::Counts,
    /// The scans read, by status, for `stube_files_scan_text_total`.
    scan_counts: scan_job::Counts,
    /// Lets one office document be read at a time.
    document_gate: document_text::Gate,
}

impl Module for Files {
    fn manifest(&self) -> Manifest {
        // Capabilities and protocols are declared by the group that first uses them: the
        // server refuses a declared capability it does not provide, and discovery would
        // advertise WebDAV before it is served (files design D1, amended).
        Manifest::new(MODULE_ID, env!("CARGO_PKG_VERSION"))
            .contract("^1.38")
            .capabilities(&[
                Capability::Db,
                Capability::Authz,
                Capability::Blobs,
                Capability::Events,
                Capability::Jobs,
                Capability::Search,
                Capability::Mcp,
                Capability::Scratch,
                Capability::Thumbnails,
                Capability::Notify,
            ])
            .protocols(&["webdav"])
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        mcp::contribute(contributions).map_err(|error| ModuleError(error.to_string()))?;
        for def in authz::types() {
            contributions.add(def);
        }
        for route in spaces::routes().into_iter().chain(folders::routes()) {
            contributions.add(path_ids::describe(route));
        }
        for route in nodes::routes() {
            contributions.add(path_ids::describe(route));
        }
        for route in copy::routes() {
            contributions.add(path_ids::describe(route));
        }
        contributions.add::<Box<dyn stube_sdk::ContentSource>>(Box::new(download::FileContent));
        for route in download::routes() {
            contributions.add(path_ids::describe(route));
        }
        for route in thumbnail::routes() {
            contributions.add(path_ids::describe(route));
        }
        add_other_forms(contributions, &self.document_gate);
        for route in mounts::routes().into_iter().chain(added_folders::routes()) {
            contributions.add(path_ids::describe(route));
        }
        for protocol in dav::protocols() {
            contributions.add(protocol);
        }
        contributions.add(mounts::instance_settings_schema());
        for route in trash::routes() {
            contributions.add(path_ids::describe(route));
        }
        for tool in trash::tools().map_err(|error| ModuleError(error.to_string()))? {
            contributions.add(tool);
        }
        for route in purge::routes() {
            contributions.add(path_ids::describe(route));
        }
        add_history(contributions)?;
        add_sync_report(contributions)?;
        add_notebooks(contributions, &self.context)?;
        add_paperwork(contributions)?;
        for route in uploads::routes() {
            contributions.add(path_ids::describe(route));
        }
        for route in changes::routes() {
            contributions.add(path_ids::describe(route));
        }
        for route in scan::routes() {
            contributions.add(path_ids::describe(route));
        }
        for route in search::routes() {
            contributions.add(path_ids::describe(route));
        }
        contributions.add::<Box<dyn ObjectResolver>>(Box::new(resolvers::FileResolver));
        contributions.add::<Box<dyn ObjectResolver>>(Box::new(resolvers::FolderResolver));
        contributions.add::<Box<dyn ObjectResolver>>(Box::new(resolvers::MountResolver));
        for event_type in events::event_types() {
            contributions.add(event_type);
        }
        contributions.add::<Box<dyn SnapshotSource>>(Box::new(snapshot::FilesSnapshot));
        for kind in scan::job_kinds() {
            contributions.add(kind);
        }
        search::contribute(contributions, &self.context);
        notices::contribute(contributions, &self.context);
        place_recovery::contribute(contributions, &self.context);
        contributions.add(subtree::kind(&self.context));
        contributions.add(EventSubscriber::new(
            "files.watcher",
            [
                "dev.stube.core.module.enabled",
                "dev.stube.core.module.disabled",
            ],
            Arc::new(watch::Rearm(Arc::clone(&self.context))),
        ));
        contributions.add(
            ClientSurface::new()
                .nav_entry(NavEntry::new("Files", "folder").named("de", "Dateien"))
                .route("/files")
                .route("/files/space/{id}")
                .route("/files/folder/{id}")
                .route("/files/file/{id}")
                .route("/files/trash/{space}")
                .route("/files/shared")
                .route("/files/mounts")
                .route("/files/save")
                .open_with("*/*", "/files/file/{id}")
                .share_target("*/*", "/files/save")
                .app(notes_app()),
        );
        contributions.add(stube_web_embed::bundle!("web/dist"));
        contributions.add(settings::schema());
        add_purge_jobs(contributions);
        add_mount_jobs(contributions);
        add_copy_and_lock_jobs(contributions);
        pdf_text::contribute(contributions, &self.context, &self.pdf_counts);
        scan_job::contribute(contributions, &self.context, &self.scan_counts);
        Ok(())
    }

    fn read_resource<'a>(
        &'a self,
        ctx: &'a dyn stube_sdk::mcp::ToolCallCtx,
        id: stube_sdk::GlobalId,
    ) -> BoxFuture<'a, Result<stube_sdk::mcp::ResourceContents, stube_sdk::Problem>> {
        use stube_sdk::mcp::ResourceContents;

        Box::pin(async move {
            let module = self
                .context
                .get()
                .ok_or_else(|| stube_sdk::Problem::core(stube_sdk::CoreProblem::Internal))?;
            let (mime, bytes, _) =
                download::bounded_content(module, ctx.principal(), &id, 4 * 1024 * 1024).await?;
            let uri = id.to_string();
            Ok(match String::from_utf8(bytes) {
                Ok(text) => ResourceContents::text(uri, mime, text),
                Err(binary) => ResourceContents::blob(uri, mime, binary.into_bytes()),
            })
        })
    }

    fn call_target<'a>(
        &'a self,
        ctx: &'a dyn stube_sdk::mcp::ToolCallCtx,
        action: &'a str,
        args: &'a serde_json::Value,
    ) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let module = self.context.get()?;
            match action {
                "rename_note" => Some(note_rename::target(module, ctx.principal(), args).await),
                "mount_attach" => Some(mount_tools::target(module, ctx.principal(), args).await),
                "move_note" => Some(note_move::target(module, ctx.principal(), args).await),
                "restore" => Some(trash::target(module, ctx.principal(), args).await),
                _ => None,
            }
        })
    }

    fn call_tool<'a>(
        &'a self,
        ctx: &'a dyn stube_sdk::mcp::ToolCallCtx,
        action: &'a str,
        args: serde_json::Value,
    ) -> BoxFuture<'a, Result<serde_json::Value, stube_sdk::Problem>> {
        Box::pin(async move {
            let module = self
                .context
                .get()
                .ok_or_else(|| stube_sdk::Problem::core(stube_sdk::CoreProblem::Internal))?;
            match action {
                "read_text" => {
                    document_text::call(module, &self.document_gate, ctx.principal(), &args).await
                }
                "stop_sync_pairing" => sync_pairings::stop::call(module, ctx, args).await,
                "sync_pairings" => sync_pairings::call(module, ctx.principal(), args).await,
                "sync_report" => sync_report::call(module, ctx.principal(), args).await,
                "list_notebooks" | "create_notebook" | "remove_notebook" | "list_notes" => {
                    notebooks::call(module, ctx, action, args).await
                }
                "get_paperwork" | "set_paperwork" | "remove_paperwork" => {
                    paperwork::call(module, ctx, action, args).await
                }
                action if mount_tools::ACTIONS.contains(&action) => {
                    mount_tools::call(module, ctx, action, args).await
                }
                "note_links" => note_links::call(module, ctx, &args).await,
                "rename_note" => note_rename::call(module, ctx, args).await,
                "move_note" => note_move::call(module, ctx, args).await,
                "list_note_tags" => note_tags::call(module, ctx, &args).await,
                "versions" | "version_text" | "restore_version" => {
                    versions::call(module, ctx, action, args).await
                }
                "list_trash" | "restore" => trash::call(module, ctx, action, args).await,
                _ => mcp::call(module, ctx, action, args).await,
            }
        })
    }

    fn migrations(&self) -> &'static [Migration] {
        MIGRATIONS
    }

    fn validate_config(&self, section: &serde_json::Value) -> Result<(), ModuleError> {
        // Warnings wait for `start`: logging is not set up while the server loads.
        FilesConfig::parse(section)?
            .validate(&config::system_paths())
            .map(drop)
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        Box::pin(async move {
            self.install_job_context(&ctx);
            let config: FilesConfig = ctx.config().map_err(|e| ModuleError(e.to_string()))?;
            // Off the async threads, as it waits for the disks.
            let check = {
                let config = config.clone();
                move || config.check(&config::system_paths())
            };
            let checked = tokio::task::spawn_blocking(check)
                .await
                .map_err(|error| ModuleError(error.to_string()))??;
            for warning in checked.warnings {
                tracing::warn!(module = MODULE_ID, "{warning}");
            }
            // At the same time: each hung disk takes its look's whole patience.
            let looks = config.external_mounts.values();
            let looks = looks.map(|mount| mounts::overlaps(&ctx, mount));
            let overlapping = futures_util::future::join_all(looks).await;
            for ((id, mount), overlaps) in config.external_mounts.iter().zip(overlapping) {
                if overlaps {
                    tracing::warn!(
                        module = MODULE_ID,
                        "modules.files.external_mounts.{id}.path: {} holds the server's own \
                         data, contains it or lies inside it; the mount stays unavailable. \
                         Name another folder",
                        mount.path.display()
                    );
                }
            }
            // The admin listing reports the mount paths' presence as startup found it.
            mounts::record_presence(checked.paths);
            Ok(())
        })
    }

    fn worker_context_ready(&self, ctx: ModuleCtx) -> Result<(), ModuleError> {
        self.install_job_context(&ctx);
        Ok(())
    }
}

fn add_sync_report(contributions: &mut Contributions) -> Result<(), ModuleError> {
    for route in sync_report::routes() {
        contributions.add(path_ids::describe(route));
    }
    for route in sync_pairings::read_routes() {
        contributions.add(path_ids::describe(route));
    }
    contributions.add(path_ids::describe(sync_pairings::contact_route()));
    contributions.add(path_ids::describe(sync_pairings::stop::route()));
    contributions.add(sync_pairings::stop::tool().map_err(|error| ModuleError(error.to_string()))?);
    contributions.add(sync_pairings::tool().map_err(|error| ModuleError(error.to_string()))?);
    contributions.add(sync_report::tool().map_err(|error| ModuleError(error.to_string()))?);
    for tool in mount_tools::tools().map_err(|error| ModuleError(error.to_string()))? {
        contributions.add(tool);
    }
    Ok(())
}

/// The routes that give a file or folder in another form: its text, an archive, a guest's form post.
fn add_other_forms(contributions: &mut Contributions, gate: &document_text::Gate) {
    for route in document_text::routes(gate) {
        contributions.add(path_ids::describe(route));
    }
    for route in archive::routes() {
        contributions.add(path_ids::describe(route));
    }
    for route in link_download::routes() {
        contributions.add(path_ids::describe(route));
    }
}

/// The app that opens notebooks. Its window is in the bundle of Files.
fn notes_app() -> AppEntry {
    AppEntry::new("notes", "Notes", "file-text")
        .named("de", "Notizen")
        .route("/notes")
        .route("/notes/book/{book}")
        .route("/notes/book/{book}/note/{note}")
}

fn add_notebooks(
    contributions: &mut Contributions,
    context: &jobs::Slot,
) -> Result<(), ModuleError> {
    note_index::contribute(contributions, context);
    contributions.add(path_ids::describe(note_links::spec()));
    contributions.add(note_links::tool().map_err(|error| ModuleError(error.to_string()))?);
    contributions.add(path_ids::describe(note_rename::spec()));
    contributions.add(path_ids::describe(note_move::spec()));
    contributions.add(note_rename::tool().map_err(|error| ModuleError(error.to_string()))?);
    contributions.add(note_move::tool().map_err(|error| ModuleError(error.to_string()))?);
    contributions.add(path_ids::describe(note_tags::spec()));
    contributions.add(note_tags::tool().map_err(|error| ModuleError(error.to_string()))?);
    for route in notebooks::routes() {
        contributions.add(path_ids::describe(route));
    }
    for tool in notebooks::tools().map_err(|error| ModuleError(error.to_string()))? {
        contributions.add(tool);
    }
    Ok(())
}

fn add_paperwork(contributions: &mut Contributions) -> Result<(), ModuleError> {
    for route in paperwork::routes() {
        contributions.add(path_ids::describe(route));
    }
    for tool in paperwork::tools().map_err(|error| ModuleError(error.to_string()))? {
        contributions.add(tool);
    }
    Ok(())
}

fn add_history(contributions: &mut Contributions) -> Result<(), ModuleError> {
    contributions.add(versions::route());
    contributions.add(versions::text_route_spec());
    contributions.add(versions::restore_route_spec());
    contributions.add(versions::restore_tool().map_err(|error| ModuleError(error.to_string()))?);
    contributions.add(versions::text_tool().map_err(|error| ModuleError(error.to_string()))?);
    contributions.add(versions::tool().map_err(|error| ModuleError(error.to_string()))?);
    Ok(())
}

fn add_purge_jobs(contributions: &mut Contributions) {
    contributions.add(JobKind::new(purge::PURGE_KIND, Arc::new(purge::PurgeJob)));
    contributions.add(JobKind::new(
        purge::RETENTION_KIND,
        Arc::new(purge::RetentionJob),
    ));
    contributions.add(
        RecurringJob::new(purge::RETENTION_KIND, purge::RETENTION_KIND, "0 3 * * *")
            .per_household(),
    );
}

fn add_mount_jobs(contributions: &mut Contributions) {
    contributions.add(mounts::recover_kind());
    contributions
        .add(JobKind::new(mounts::DETACH_KIND, Arc::new(mounts::DetachJob)).household_visible());
    contributions.add(mounts::recover_schedule());
    // The scheduler only enqueues attachments whose `scan_interval` elapsed; it runs
    // often enough that the longest interval is never late by much.
    contributions.add(
        RecurringJob::new(scan::PERIODIC_JOB, scan::PERIODIC_JOB, "*/1 * * * *").per_household(),
    );
}

fn add_copy_and_lock_jobs(contributions: &mut Contributions) {
    contributions.add(copy::job_kind());
    contributions.add(JobKind::new(
        dav::locks::LOCK_SWEEP_JOB,
        Arc::new(dav::locks::LockSweep),
    ));
    contributions.add(
        RecurringJob::new(
            dav::locks::LOCK_SWEEP_JOB,
            dav::locks::LOCK_SWEEP_JOB,
            "0 * * * *",
        )
        .per_household(),
    );
}

impl Files {
    fn install_job_context(&self, ctx: &ModuleCtx) {
        jobs::remember_context(ctx);
        copy::install(ctx);
        scan::install(ctx);
        // Counted by whichever process runs the job: the server, or a worker.
        ctx.metrics().register(
            "pdf_text",
            "PDFs read for their words, by how reading ended",
            self.pdf_counts.clone(),
        );
        ctx.metrics().register(
            "scan_text",
            "Scanned PDFs read for their words, by how reading ended",
            self.scan_counts.clone(),
        );
        let _ = self.context.set(ctx.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_declares_provided_capabilities() {
        let manifest = Files::default().manifest();

        assert_eq!(manifest.id, "files");
        assert_eq!(manifest.contract, "^1.38");
        assert!(manifest.default_enabled);
        assert_eq!(manifest.protocols, ["webdav"]);
        assert_eq!(
            manifest.capabilities,
            [
                Capability::Db,
                Capability::Authz,
                Capability::Blobs,
                Capability::Events,
                Capability::Jobs,
                Capability::Search,
                Capability::Mcp,
                Capability::Scratch,
                Capability::Thumbnails,
                Capability::Notify,
            ]
        );
    }

    #[test]
    fn empty_section_is_valid() {
        assert_eq!(
            Files::default().validate_config(&serde_json::json!({})),
            Ok(())
        );
    }
}
