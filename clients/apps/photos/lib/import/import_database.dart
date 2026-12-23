import 'package:drift/drift.dart';

import 'import_errors.dart';

part 'import_database.g.dart';

/// Schema version this build writes and the only one it reads.
const int importSchemaVersion = 3;

/// The states an import item moves through (design D3); the database rejects
/// anything else. There is deliberately no silent "expired".
const List<String> importItemStates = <String>[
  'staged',
  'hashing',
  'waiting_network',
  'uploading',
  'linking',
  'waiting_asset',
  'adding_to_album',
  'done',
  'held',
  'skipped',
  'failed',
  'cancelled',
];

/// The parts an item can be: a lone file, or the still or motion half of a Live
/// Photo (the two share a `group_id`).
const List<String> importItemParts = <String>['single', 'still', 'motion'];

/// One share: the files the person confirmed together. Times are Unix
/// milliseconds (UTC).
@DataClassName('ImportBatchRow')
class ImportBatches extends Table {
  @override
  String get tableName => 'import_batch';

  /// The batch's id (app-generated).
  TextColumn get id => text()();

  /// When the share arrived.
  IntColumn get createdAt => integer()();

  /// When the person confirmed it; empty until then.
  IntColumn get confirmedAt => integer().nullable()();

  /// The server the account signed in to.
  TextColumn get server => text()();

  /// The account's id on [server].
  TextColumn get account => text()();

  /// The household the files are imported into.
  TextColumn get householdId => text()();

  /// The album the person chose; empty means private, no album.
  TextColumn get albumId => text().nullable()();

  /// The role the album list reported for [albumId] when it was chosen.
  TextColumn get albumRole => text().nullable()();

  /// The acknowledgement that the album's audience cannot be checked: the album
  /// id and the time, once the person gave it.
  TextColumn get albumAck => text().nullable()();

  /// The landing folder the batch imports into, once one is chosen.
  TextColumn get landingFolder => text().nullable()();

  /// Whether the person allowed mobile data for this share, and this share
  /// only (design D10).
  BoolColumn get cellularOk => boolean().withDefault(const Constant(false))();

  /// The batch's state.
  TextColumn get state => text().withDefault(const Constant('staged'))();

  /// The named cause of a held or failed batch, never raw error text.
  TextColumn get reason => text().nullable()();

  /// Since when the batch has needed the person's decision.
  IntColumn get attentionSince => integer().nullable()();

  @override
  Set<Column<Object>> get primaryKey => {id};
}

/// One file of a batch.
@DataClassName('ImportItemRow')
class ImportItems extends Table {
  @override
  String get tableName => 'import_item';

  /// The item's id (app-generated); also the uploader's item key.
  TextColumn get id => text()();

  /// The [ImportBatches.id] this item belongs to.
  TextColumn get batchId => text()();

  /// Ties the still and motion parts of one Live Photo together.
  TextColumn get groupId => text().nullable()();

  /// One of [importItemParts].
  TextColumn get part => text().customConstraint(
    'NOT NULL CHECK (part IN (\'single\', \'still\', \'motion\'))',
  )();

  /// The name of the staged copy in the app's staging directory.
  TextColumn get stagedName => text()();

  /// The name shown to the person and given to the Files entry.
  TextColumn get displayName => text()();

  /// The file's media type.
  TextColumn get mediaType => text()();

  /// Byte length of the staged copy.
  IntColumn get size => integer()();

  /// BLAKE3 of the staged copy, lowercase hex, once hashed.
  TextColumn get blake3 => text().nullable()();

  /// One of [importItemStates].
  TextColumn get state => text().customConstraint(
    'NOT NULL DEFAULT \'staged\' CHECK (state IN (\'staged\', \'hashing\', '
    '\'waiting_network\', \'uploading\', \'linking\', \'waiting_asset\', '
    '\'adding_to_album\', \'done\', \'held\', \'skipped\', \'failed\', '
    '\'cancelled\'))',
  )();

  /// The named cause of a held or failed item, never raw error text.
  TextColumn get reason => text().nullable()();

  /// The resumable upload's idempotency key, stored before the request is sent.
  TextColumn get uploadKey => text().nullable().unique()();

  /// The resumable upload's server path, once the server created it.
  TextColumn get uploadPath => text().nullable()();

  /// Key of the `POST /files` request that fails on a name conflict.
  TextColumn get createKey => text().unique()();

  /// Key of the `POST /files` request that renames on a conflict; written
  /// before that request is sent, never changed after.
  TextColumn get createKeyRename => text().nullable().unique()();

  /// Key of the request that adds the asset to the album.
  TextColumn get addKey => text().unique()();

  /// The Files entry the item is linked to.
  TextColumn get fileId => text().nullable()();

  /// The Photos asset the linked file became.
  TextColumn get assetId => text().nullable()();

  /// Whether the asset joined the album.
  BoolColumn get albumAdded => boolean().withDefault(const Constant(false))();

  /// Item-level failures counted so far.
  IntColumn get attempts => integer().withDefault(const Constant(0))();

  /// Earliest time of the next attempt.
  IntColumn get nextAttemptAt => integer().nullable()();

  /// The last deliberate key replacement or restage, as a fixed code such as
  /// `add_key:album_changed`; empty while every key is its first.
  TextColumn get keyReplaced => text().nullable()();

  /// The landing folder the keys of the create requests were last claimed for:
  /// the parent in their bodies. A body is fixed per key, so a key is never used
  /// for another parent; null until a create is first claimed.
  TextColumn get createParent => text().nullable()();

  /// How often the server said the item's blob is missing after the app
  /// believed it was uploaded (a `404` of the create, folder fine).
  IntColumn get blobMisses => integer().withDefault(const Constant(0))();

  /// When the album step first looked for the item's asset (epoch ms); the wait
  /// for the asset is bounded from here (design D6). Null until then.
  IntColumn get assetWaitSince => integer().nullable()();

  /// When the item last started its week afresh (epoch ms): the person's Retry, or the share going
  /// on after a hold of its landing folder. The 7-day prompt counts from here when set, else from
  /// the share's confirmation (design A27). Null until then.
  IntColumn get retriedAt => integer().nullable()();

  @override
  Set<Column<Object>> get primaryKey => {id};
}

/// The folder an account imports into, one current row per account and
/// household (design D5).
@DataClassName('LandingFolderRow')
class LandingFolders extends Table {
  @override
  String get tableName => 'landing_folder';

  /// Row id; at most one row per account and household exists.
  IntColumn get id => integer().autoIncrement()();

  /// The server the account signed in to.
  TextColumn get server => text()();

  /// The account's id on [server].
  TextColumn get account => text()();

  /// The household whose home space holds the folder.
  TextColumn get householdId => text()();

  /// `stube:files:folder:<uuid>` of the folder.
  TextColumn get folderId => text()();

  /// The name the app gave the folder.
  TextColumn get name => text()();

  /// When the app created it.
  IntColumn get createdAt => integer()();

  /// When the folder was last verified at execution time.
  IntColumn get verifiedAt => integer().nullable()();

  /// What the last check of the folder found shared (a hash of the shares and links on the
  /// folder and its ancestors, no names), written when it held a batch for `folder_shared`.
  /// What "Import anyway" acknowledges is exactly this. Null: nothing found shared.
  TextColumn get audienceSeen => text().nullable()();

  /// The hash the person acknowledged with "Import anyway"; a later check passes while the folder
  /// is this one and what it finds is exactly this. Null: nothing acknowledged.
  TextColumn get audienceAck => text().nullable()();

  /// When [audienceAck] was written (milliseconds since the Unix epoch).
  IntColumn get audienceAckAt => integer().nullable()();

  @override
  List<Set<Column<Object>>> get uniqueKeys => [
    {server, account, householdId},
  ];
}

/// The account a database file belongs to, pinned on its first open.
///
/// One row, kept single by the primary key and `CHECK (id = 1)`: whoever opens
/// the file first decides the scope, even while the file is still empty.
@DataClassName('ImportScopeRow')
class ImportScopes extends Table {
  @override
  String get tableName => 'import_scope';

  /// Always 1.
  IntColumn get id => integer().customConstraint('NOT NULL CHECK (id = 1)')();

  /// The server the file belongs to.
  TextColumn get server => text()();

  /// The account's id on [server].
  TextColumn get account => text()();

  /// Set, in the transaction that stops every batch, while the account signs
  /// out: no handle on this file takes a new batch, item or landing folder
  /// until the sign-out has finished or the account signed in again.
  BoolColumn get signingOut => boolean().withDefault(const Constant(false))();

  /// Advanced when a sign-out ends or the account signs in again: a handle
  /// opened under an older epoch never writes again, so none revives silently.
  IntColumn get epoch => integer().withDefault(const Constant(0))();

  /// The one sign-out that is tearing the account down, by token. Taken in the
  /// transaction that sets [signingOut], cleared when the sign-out ends or gives
  /// up. Every destructive step of the teardown, and the end of the sign-out,
  /// run only while this is still the caller's token, so a second sign-out, a
  /// sign-in or a handle from before cannot undo or repeat it.
  TextColumn get teardownOwner => text().nullable()();

  /// When the owner last proved it was alive (milliseconds since the Unix epoch).
  /// A teardown whose lease ran out was cut off (a crash): another sign-out may
  /// take it over and finish it.
  IntColumn get teardownLeaseAt => integer().nullable()();

  @override
  Set<Column<Object>> get primaryKey => {id};
}

/// The drift database behind `ImportQueue`; use that, not this, from the app.
@DriftDatabase(
  tables: [ImportScopes, ImportBatches, ImportItems, LandingFolders],
)
class ImportDatabase extends _$ImportDatabase {
  /// Opens the queue on [executor]; migrations run on first use.
  ImportDatabase(super.executor);

  @override
  int get schemaVersion => importSchemaVersion;

  @override
  MigrationStrategy get migration => MigrationStrategy(
    onCreate: (m) => m.createAll(),
    // Drift routes every version change here, downgrades included.
    onUpgrade: (m, from, to) async {
      if (from > to) throw ImportSchemaTooNew(found: from, supported: to);
      if (from < 2 && to >= 2) {
        // Version 2: what was found shared in the landing folder and what the person
        // acknowledged. A row of version 1 has neither: nothing was acknowledged.
        await m.addColumn(landingFolders, landingFolders.audienceSeen);
        await m.addColumn(landingFolders, landingFolders.audienceAck);
        await m.addColumn(landingFolders, landingFolders.audienceAckAt);
      }
      if (from < 3 && to >= 3) {
        // Version 3: when an item last started its week afresh. A row of version 2 never did: its
        // week counts from the share's confirmation.
        await m.addColumn(importItems, importItems.retriedAt);
      }
    },
  );
}
