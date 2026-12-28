import 'package:drift/drift.dart';

import 'backup_ledger.dart';
import 'ledger_database.dart';
import 'ledger_upload_state_store.dart' show ItemKeyCodec;

/// What the ledger knows about one device's backup, read in one transaction (mobile-apps 18.1b).
///
/// Counts are of ledger resources (a live photo is a photo and a paired video), the unit the
/// engine itself counts in. The row lists are the newest ones only, at most the requested
/// limit; the counts are of everything.
final class LedgerStatusSnapshot {
  /// A snapshot.
  const LedgerStatusSnapshot({
    required this.total,
    required this.done,
    required this.failed,
    required this.queued,
    required this.leftOut,
    required this.failedRows,
    required this.openRows,
    required this.lastCompletedRun,
    required this.lastRunCompleted,
    required this.storagePause,
    this.unreadShared = 0,
    this.tooLarge = 0,
    this.tooLargeRows = const [],
  });

  /// Items of shared albums that wait because they could not be read.
  final int unreadShared;

  /// Every resource the ledger holds for the device.
  final int total;

  /// Resources that are backed up.
  final int done;

  /// Resources that failed and wait for a manual retry.
  final int failed;

  /// Resources that will be sent: `pending`, or in flight in a run that is no longer going.
  final int queued;

  /// Resources the engine left out (`skipped`) and will not send by itself.
  final int leftOut;

  /// The newest failed rows, at most the requested limit.
  final List<AssetRow> failedRows;

  /// The newest rows that are neither `done` nor `failed`, at most the requested limit.
  final List<AssetRow> openRows;

  /// When the last run that ran to its end finished (an earlier success stays a fact even when a
  /// later run was interrupted), or null when none did or the ledger holds several devices (a
  /// run is not recorded per device, so it could be another device's).
  final DateTime? lastCompletedRun;

  /// Whether the newest run, finished or not, ran to its end (ended, no stop reason) and could be
  /// this device's. Only then did a scan see the whole library: a newer run that was started and
  /// interrupted means an older success no longer says the ledger is complete.
  final bool lastRunCompleted;

  /// The pause for a full store that the device row holds (schema 2), whether or not its time has
  /// passed; the caller decides with its clock. Null when there is none.
  final StoragePause? storagePause;

  /// The part of [leftOut] the server refused as too large.
  final int tooLarge;

  /// The newest of them, at most the requested limit; [openRows] leaves them out.
  final List<AssetRow> tooLargeRows;

  /// Resources that are not backed up.
  int get notBackedUp => queued + leftOut;
}

const _open = ['pending', 'hashing', 'uploading', 'linking', 'skipped'];

/// The most rows one list may hold, whatever the caller asks for.
const photosBackupMaxListRows = 500;

/// Scoped reads and the retry for the Backup screen. Every call names a device of this ledger's
/// account (an unknown one is [LedgerUnknownDevice]); no query reaches another device's rows.
extension BackupLedgerStatus on BackupLedger {
  /// The state of [deviceId], with up to [listLimit] rows of each list. The limit is held between
  /// 0 and [photosBackupMaxListRows]: SQLite reads a negative `LIMIT` as no limit at all.
  Future<LedgerStatusSnapshot> readStatus(
    String deviceId, {
    required int listLimit,
  }) => _guard(
    (type) => LedgerReadFailed(causeType: type),
    () => database.transaction(() async {
      final db = database;
      await _requireDevice(db, deviceId);
      final limit = listLimit.clamp(0, photosBackupMaxListRows);
      final counts = await _counts(db, deviceId);
      final newestFirst = <OrderingTerm Function($AssetsTable)>[
        (a) => OrderingTerm.desc(coalesce([a.takenAt, a.modifiedAt])),
        (a) => OrderingTerm.asc(a.localId),
        (a) => OrderingTerm.asc(a.resource),
      ];
      final failedRows =
          await (db.select(db.assets)
                ..where(
                  (a) =>
                      a.deviceId.equals(deviceId) & a.status.equals('failed'),
                )
                ..orderBy(newestFirst)
                ..limit(limit))
              .get();
      Expression<bool> tooLarge($AssetsTable a) =>
          a.status.equals('skipped') &
          a.lastProblem.isNotNull() &
          a.lastProblem.equals('payload-too-large');
      final openRows =
          await (db.select(db.assets)
                ..where(
                  (a) =>
                      a.deviceId.equals(deviceId) &
                      a.status.isIn(_open) &
                      tooLarge(a).not(),
                )
                ..orderBy(newestFirst)
                ..limit(limit))
              .get();
      // Their own limit: however much else waits, these are named.
      final tooLargeRows =
          await (db.select(db.assets)
                ..where((a) => a.deviceId.equals(deviceId) & tooLarge(a))
                ..orderBy(newestFirst)
                ..limit(limit))
              .get();
      final single = (await db.select(db.devices).get()).length == 1;
      final latest = single
          ? await (db.select(db.runs)
                  ..orderBy([(r) => OrderingTerm.desc(r.id)])
                  ..limit(1))
                .getSingleOrNull()
          : null;
      final lastGood = single
          ? await (db.select(db.runs)
                  ..where((r) => r.endedAt.isNotNull() & r.stopReason.isNull())
                  ..orderBy([(r) => OrderingTerm.desc(r.id)])
                  ..limit(1))
                .getSingleOrNull()
          : null;
      return LedgerStatusSnapshot(
        total: counts.values.fold(0, (a, b) => a + b),
        done: counts['done'] ?? 0,
        failed: counts['failed'] ?? 0,
        leftOut: counts['skipped'] ?? 0,
        queued: _open
            .where((s) => s != 'skipped')
            .fold(0, (sum, s) => sum + (counts[s] ?? 0)),
        failedRows: failedRows,
        openRows: openRows,
        lastCompletedRun: lastGood == null
            ? null
            : DateTime.fromMillisecondsSinceEpoch(lastGood.endedAt!),
        lastRunCompleted:
            latest != null &&
            latest.endedAt != null &&
            latest.stopReason == null,
        storagePause: await storagePause(deviceId),
        unreadShared: (await unreadSharedIds(deviceId)).length,
        tooLarge: await db.assets
            .count(where: (a) => a.deviceId.equals(deviceId) & tooLarge(a))
            .getSingle(),
        tooLargeRows: tooLargeRows,
      );
    }),
  );

  /// The size in bytes of each resource of [deviceId] that [itemKeys] name and the ledger knows
  /// the size of. A key that is not an item key, or names nothing here, is left out.
  Future<Map<String, int>> sizesOf(
    String deviceId,
    Iterable<String> itemKeys,
  ) => _guard((type) => LedgerReadFailed(causeType: type), () async {
    final sizes = <String, int>{};
    for (final key in itemKeys) {
      final ({String localId, String resource}) id;
      try {
        id = ItemKeyCodec.decode(key);
      } on FormatException {
        continue;
      }
      final row =
          await (database.select(database.assets)..where(
                (a) =>
                    a.deviceId.equals(deviceId) &
                    a.localId.equals(id.localId) &
                    a.resource.equals(id.resource),
              ))
              .getSingleOrNull();
      final size = row?.size;
      if (size != null) sizes[key] = size;
    }
    return sizes;
  });

  /// The last completion and latest stop since automatic backup was enabled.
  /// As on the Backup screen, a partial handoff still has a stop reason.
  Future<({DateTime? success, String? stopReason})> lastOutcome({
    required DateTime since,
  }) => _guard(
    (type) => LedgerReadFailed(causeType: type),
    () => database.transaction(() async {
      final db = database;
      final cutoff = since.millisecondsSinceEpoch;
      final ended = db.select(db.runs)
        ..where((r) => r.endedAt.isBiggerOrEqualValue(cutoff))
        ..orderBy([(r) => OrderingTerm.desc(r.id)])
        ..limit(1);
      final newest = await ended.getSingleOrNull();
      final success = newest?.stopReason == null
          ? newest
          : await (ended..where((r) => r.stopReason.isNull()))
                .getSingleOrNull();
      return (
        success: success == null
            ? null
            : DateTime.fromMillisecondsSinceEpoch(success.endedAt!),
        stopReason: newest?.stopReason,
      );
    }),
  );

  /// Puts the failed rows of [deviceId] back to `pending` with a fresh attempt count and no
  /// problem, in one statement, and returns how many it moved.
  ///
  /// Only rows that are `failed` at that moment: a row that was edited, sent or retried since
  /// the screen was drawn is not `failed` and is left alone, so a stale or repeated call moves
  /// nothing. Nothing else about a row changes (its hash, upload, Files link, any wait and
  /// every other device's rows stay), and no folder, privacy or storage state is touched.
  Future<int> retryFailed(String deviceId) => _guard(
    (type) => LedgerWriteFailed(causeType: type),
    () => database.transaction(() async {
      final db = database;
      await _requireDevice(db, deviceId);
      return (db.update(db.assets)..where(
            (a) => a.deviceId.equals(deviceId) & a.status.equals('failed'),
          ))
          .write(
            const AssetsCompanion(
              status: Value('pending'),
              attempts: Value(0),
              lastProblem: Value(null),
            ),
          );
    }),
  );
}

Future<Map<String, int>> _counts(LedgerDatabase db, String deviceId) async {
  final count = db.assets.localId.count();
  final rows =
      await (db.selectOnly(db.assets)
            ..addColumns([db.assets.status, count])
            ..where(db.assets.deviceId.equals(deviceId))
            ..groupBy([db.assets.status]))
          .get();
  return {for (final r in rows) r.read(db.assets.status)!: r.read(count)!};
}

Future<void> _requireDevice(LedgerDatabase db, String deviceId) async {
  final device = await (db.select(
    db.devices,
  )..where((d) => d.id.equals(deviceId))).getSingleOrNull();
  if (device == null) throw const LedgerUnknownDevice();
}

// A driver error can carry a statement and its values; only a fixed code and the type leave.
// Every body here is one statement or one transaction, or only reads, so it can be tried again.
Future<T> _guard<T>(
  LedgerException Function(String causeType) failure,
  Future<T> Function() body,
) async {
  try {
    return await whenLedgerUnlocked(body);
  } on LedgerException {
    rethrow;
  } on Object catch (cause, stack) {
    Error.throwWithStackTrace(failure(cause.runtimeType.toString()), stack);
  }
}
