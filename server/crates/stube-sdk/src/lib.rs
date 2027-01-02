//! The public Stube SDK: the module contract and the registry that holds modules.
//!
//! Every public item is part of the module contract, so every one is documented.

#![deny(missing_docs)]

pub mod actions;
pub mod activity;
pub mod authz;
pub mod background_activity;
pub mod blobs;
pub mod catch_up;
pub mod changes;
pub mod collections;
pub mod conditional;
pub mod content;
pub mod contributions;
pub mod ctx;
#[doc(hidden)]
pub mod database;
pub mod dates;
pub mod events;
pub mod exports;
pub mod household_modules;
pub mod http;
pub mod http_outbound;
pub mod icons;
pub mod idempotency;
pub mod ids;
pub mod jobs;
pub mod language;
pub mod mcp;
mod migration;
mod module;
pub mod notify;
pub mod objects;
pub mod page;
pub mod pattern;
pub mod principal;
pub mod problem;
pub mod purge;
pub mod records;
mod registry;
pub mod route;
pub mod scope;
pub mod scratch;
pub mod sealer;
pub mod search;
pub mod server_folders;
pub mod settings;
pub mod snapshot;
pub mod surface;
pub mod tag_subject;
pub mod thumbnails;
pub mod web;
pub mod web_contract;
pub mod well_known;

#[cfg(test)]
mod wit;

/// A boxed, sendable future; the contract uses it instead of `async fn` in traits (R24).
pub type BoxFuture<'a, T> = std::pin::Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The database types modules use, at the core's versions.
pub mod db {
    pub use sqlx;
}

/// The `utoipa` crate (`OpenAPI` 3.1 types and derive macros) modules use to describe
/// their operations in a route contribution (R65).
pub use utoipa as openapi;

/// The `semver` crate, whose `Version` the contract API uses.
pub use semver;
/// The `time` crate, whose `OffsetDateTime` the contract API uses.
pub use time;

pub use activity::{
    Activity, ActivityAggregate, ActivityError, ActivityRecord, ActivityType, FeedPage, FeedQuery,
    NewActivity,
};
pub use authz::{
    Access, Authz, AuthzError, AuthzTypeDef, IssuedToken, LinkTokenIssuer, ListedObjects,
    ObjectRef, SubjectRef, TupleKey, TupleWrite,
};
pub use background_activity::{BackgroundActivityProvider, BackgroundActivitySnapshot};
pub use blobs::{
    BlobError, BlobHash, BlobMeta, BlobRead, Blobs, ByteRange, ByteStream, Grant, PutReceipt,
    QuotaScope, StorageSpace,
};
pub use changes::{
    AuthzChangeFilter, ChangeFilter, ChangeKind, ChangeSet, Changes, SyncPosition, SyncState,
};
pub use conditional::{ETAG_CODINGS, ETag, IfMatch, IfNoneMatch, IfNoneMatchFailed, NotModified};
pub use content::{
    Content, ContentGrant, ContentMeta, ContentRead, ContentReader, ContentSource, Presence,
};
pub use contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, Contributions,
    DuplicateValidator, Validators,
};
pub use ctx::{
    CapabilityError, MetricCollision, ModuleConfigError, ModuleCtx, ModuleMetrics, SharedMetrics,
};
pub use dates::{DateSource, DatedObject, DatedObjects, Dates};
pub use events::{
    DeliveryTx, EventEnvelope, EventError, EventHandler, EventId, EventSubscriber, EventType,
    Events, NewEvent, RecordMatch, SubscriberScope,
};
pub use exports::{
    ExportFormat, ExportSink, ExportTarget, Exporter, FileReader, FileWriter, ImportSource,
    Importer,
};
pub use http::HouseholdPrincipal;
pub use http_outbound::{EgressError, HttpOutbound, OutboundRequest, OutboundResponse, Reason};
pub use idempotency::{
    IdemBegin, IdemKey, IdemTicket, Idempotency, IdempotencyCompletion, StoredResponse,
};
pub use ids::{AccountId, GlobalId, HouseholdId, Id, IdError, IdKind, SessionId};
pub use jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobError, JobHandler, JobId, JobKind, JobOutcome,
    JobPayload, Jobs, RecurringJob, ScheduleId, ScheduleRequest, typed_handler,
};
pub use language::{Language, Languages};
pub use migration::Migration;
pub use module::{Capability, Hosts, MODULE_CONTRACT_VERSION, Manifest, Module, ModuleError};
pub use objects::{LinePlace, ObjectResolver, ObjectSummary, SharedSpace, SummaryLine};
pub use page::{Cursors, Page, PageRequest, query_fingerprint};
pub use pattern::{InvalidPattern, TypePattern};
pub use principal::{
    AppPasswordVerifier, ClientId, INSTANCE_ADMIN_SCOPE, Jti, LinkLookup, LinkState, Principal,
    PrincipalKind, Role, Scopes, SignatureCheck, TokenVerifier, UPLOAD_SCOPE,
};
pub use problem::{CoreProblem, FieldError, Problem};
pub use purge::{PurgeHook, PurgeHookValidator, default_purge};
pub use registry::{CORE_ID, ModulesConfig, RESERVED_IDS, Registry, RegistryError, StartupOrder};
pub use route::{
    AuthMethods, Deprecation, DeprecationError, ErrorFormat, IdempotencyMode, ProtocolMethods,
    ProtocolSpec, RouteMeta, RouteSpec, ScopeLevel,
};
pub use scope::{Actor, EventRef, HouseholdTx, JobRef, TxScope, TxSource};
pub use scratch::{Scratch, ScratchError, ScratchFile, ScratchUsage};
pub use search::{
    DocumentPage, DocumentSource, Embedding, EmbeddingSpace, Facet, FacetCount, FacetFilter,
    FacetValues, IndexDocument, QueryEmbedder, Search, SearchError, SearchHit, SearchMode,
    SearchPage, SearchQuery, SearchSource, SearchSummaries,
};
pub use server_folders::ServerFolders;
pub use settings::{
    CompiledInstanceSettings, CompiledSettings, EffectiveSettings, InstanceAuditEntry,
    InstanceDocument, InstanceSettings, InstanceSettingsSchema, InstanceSettingsSchemaValidator,
    Settings, SettingsSchema, SettingsSchemaError,
};
pub use snapshot::{BackfillDecl, SnapshotPage, SnapshotRecord, SnapshotSource};
pub use tag_subject::TagSubject;
pub use thumbnails::{Thumbnail, ThumbnailSize, Thumbnails};
pub use web_contract::WEB_CONTRACT_VERSION;
pub use well_known::WellKnownClaim;
