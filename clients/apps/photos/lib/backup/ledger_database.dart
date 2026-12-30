import 'package:drift/drift.dart';

import 'ledger_errors.dart';

part 'ledger_database.g.dart';

/// Per-asset-resource pipeline states (mobile-apps D6), as stored in
/// `asset.status`.
const List<String> ledgerStatuses = <String>[
  'pending',
  'hashing',
  'uploading',
  'linking',
  'done',
  'skipped',
  'failed',
];

/// Schema version this build writes. It also reads versions 1 to 3 and upgrades them in place:
/// the rows stay, the new columns start empty (no wait, no pause, no shared album, no item
/// backed up without its edit).
const int ledgerSchemaVersion = 4;

/// A device the account backs up from. Times are Unix milliseconds (UTC).
@DataClassName('DeviceRow')
class Devices extends Table {
  @override
  String get tableName => 'device';

  /// The device's local id (app-generated).
  TextColumn get id => text()();

  /// The server the account signed in to.
  TextColumn get server => text()();

  /// The account's id on [server].
  TextColumn get account => text()();

  /// The household the account backs up into.
  TextColumn get household => text()();

  /// The device name shown to the person; names `Photos/<name>` on the server.
  TextColumn get name => text()();

  /// `stube:files:folder:<uuid>` of `Photos/<device name>`.
  TextColumn get rootFolderId => text().nullable()();

  /// When the device was registered.
  IntColumn get createdAt => integer()();

  /// Which storage the server said is full (a `StorageScope` name) while a pause for it holds;
  /// empty otherwise. Added in schema 2.
  TextColumn get storageScope => text().nullable()();

  /// When the pause for a full store is looked at again, Unix milliseconds. Empty when there
  /// is no pause. Added in schema 2.
  IntColumn get storageRecheckAt => integer().nullable()();

  @override
  Set<Column<Object>> get primaryKey => {id};
}

/// One backed-up resource of a library asset. `resource` is `photo`, `video`,
/// `paired_video` or `alternate`.
@DataClassName('AssetRow')
class Assets extends Table {
  @override
  String get tableName => 'asset';

  /// The platform's asset id (`PHAsset.localIdentifier`, or MediaStore `_ID`
  /// plus volume).
  TextColumn get localId => text()();

  /// Which resource of the asset: `photo`, `video`, `paired_video` or
  /// `alternate`.
  TextColumn get resource => text()();

  /// The [Devices.id] this resource is backed up from.
  TextColumn get deviceId => text()();

  /// The platform's last-modified time; a change makes the resource pending.
  IntColumn get modifiedAt => integer()();

  /// Byte length of the hashed content.
  IntColumn get size => integer().nullable()();

  /// BLAKE3 of the hashed content.
  TextColumn get blake3 => text().nullable()();

  /// One of [ledgerStatuses]; the database rejects anything else.
  TextColumn get status => text().customConstraint(
    'NOT NULL CHECK (status IN (\'pending\', \'hashing\', \'uploading\', '
    '\'linking\', \'done\', \'skipped\', \'failed\'))',
  )();

  /// Item-level failures counted so far.
  IntColumn get attempts => integer().withDefault(const Constant(0))();

  /// A problem code, never raw error text.
  TextColumn get lastProblem => text().nullable()();

  /// The resumable upload's URL, stored before the request is sent.
  TextColumn get uploadUrl => text().nullable()();

  /// The upload's idempotency key.
  TextColumn get idemKey => text().nullable()();

  /// BLAKE3 of the content [uploadUrl] and [idemKey] belong to. [blake3] is the
  /// latest fresh hash and may differ; an upload resumes only when they match.
  TextColumn get uploadBlake3 => text().nullable()();

  /// Byte length of the content [uploadUrl] and [idemKey] belong to.
  IntColumn get uploadSize => integer().nullable()();

  /// The Files entry this resource is linked to once done.
  TextColumn get fileId => text().nullable()();

  /// The name of that Files entry.
  TextColumn get fileName => text().nullable()();

  /// BLAKE3 of the content that Files entry holds. Set when the resource is
  /// done and kept when a modification resets the row, so a later hash can tell
  /// an edit (different content) from a metadata-only change (same content).
  TextColumn get fileBlake3 => text().nullable()();

  /// Byte length of that content.
  IntColumn get fileSize => integer().nullable()();

  /// When the media was taken.
  IntColumn get takenAt => integer().nullable()();

  /// Before this time (Unix milliseconds) the server asked not to be sent this resource again
  /// (`Retry-After`, or the backoff). Any change of the row's state or content clears it, so a
  /// new generation never inherits it. Added in schema 2.
  IntColumn get retryNotBefore => integer().nullable()();

  /// The ids of the iCloud Shared Albums the item was listed from, as a JSON list; empty for an
  /// item of the library itself. Added in schema 3.
  TextColumn get sharedAlbumIds => text().nullable()();

  /// Whether the content last hashed is the untouched resource of an edited item, because the
  /// phone has no edited version to copy (mobile-apps D6). A `done` row with it is backed up
  /// without its edit, and every later run tries the edit again. Added in schema 4.
  BoolColumn get originalOnly => boolean().nullable()();

  @override
  Set<Column<Object>> get primaryKey => {deviceId, localId, resource};
}

/// One engine run's bookkeeping.
@DataClassName('RunRow')
class Runs extends Table {
  @override
  String get tableName => 'run';

  /// The run's id.
  IntColumn get id => integer()();

  /// When the run started.
  IntColumn get startedAt => integer().nullable()();

  /// When the run ended; empty while it runs.
  IntColumn get endedAt => integer().nullable()();

  /// What started the run (scheduled, new media, user).
  TextColumn get trigger => text().nullable()();

  /// Resources uploaded in the run.
  IntColumn get uploaded => integer().nullable()();

  /// Resources skipped in the run.
  IntColumn get skipped => integer().nullable()();

  /// Resources that failed in the run.
  IntColumn get failed => integer().nullable()();

  /// Bytes sent in the run.
  IntColumn get bytes => integer().nullable()();

  /// Why the run ended early, if it did.
  TextColumn get stopReason => text().nullable()();

  @override
  Set<Column<Object>> get primaryKey => {id};
}

/// The drift database behind `BackupLedger`; use that, not this, from the app.
@DriftDatabase(tables: [Devices, Assets, Runs])
class LedgerDatabase extends _$LedgerDatabase {
  /// Opens the ledger on [executor]; migrations run on first use.
  LedgerDatabase(super.executor);

  @override
  int get schemaVersion => ledgerSchemaVersion;

  Future<void> _addColumnOnce(
    Migrator m,
    TableInfo<Table, Object?> table,
    GeneratedColumn<Object> column,
  ) async {
    final present = await customSelect(
      'SELECT 1 FROM pragma_table_info(?) WHERE name = ?',
      variables: [
        Variable.withString(table.actualTableName),
        Variable.withString(column.name),
      ],
    ).get();
    if (present.isEmpty) await m.addColumn(table, column);
  }

  @override
  MigrationStrategy get migration => MigrationStrategy(
    onCreate: (m) => m.createAll(),
    // Drift routes every version change here, downgrades included.
    onUpgrade: (m, from, to) async {
      if (from > to) throw LedgerSchemaTooNew(found: from, supported: to);
      if (from >= 1 && from <= 3 && to == 4) {
        // Nullable columns only: every row is kept as it is, with no wait, no pause and no
        // shared album. All or nothing, and a column an earlier attempt already made is not
        // made twice.
        await transaction(() async {
          await _addColumnOnce(m, devices, devices.storageScope);
          await _addColumnOnce(m, devices, devices.storageRecheckAt);
          await _addColumnOnce(m, assets, assets.retryNotBefore);
          await _addColumnOnce(m, assets, assets.sharedAlbumIds);
          await _addColumnOnce(m, assets, assets.originalOnly);
        });
        return;
      }
      throw StateError('no ledger migration from $from to $to');
    },
  );
}
