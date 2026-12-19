import 'package:drift/drift.dart';

import 'backup_ledger.dart';
import 'ledger_database.dart';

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
  });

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

  /// When the last run that ran to its end finished, or null when none did or the ledger holds
  /// several devices (a run is not recorded per device, so it could be another device's).
  final DateTime? lastCompletedRun;

  /// Whether the newest ended run ran to its end (no stop reason) and could be this device's.
  /// Only then did a scan see the whole library; without it nothing says the ledger is complete.
  final bool lastRunCompleted;

  /// Resources that are not backed up.
  int get notBackedUp => queued + leftOut;
}

const _open = ['pending', 'hashing', 'uploading', 'linking', 'skipped'];

/// Scoped reads and the retry for the Backup screen. Every call names a device of this ledger's
/// account (an unknown one is [LedgerUnknownDevice]); no query reaches another device's rows.
extension BackupLedgerStatus on BackupLedger {
  /// The state of [deviceId], with up to [listLimit] rows of each list.
  Future<LedgerStatusSnapshot> readStatus(
    String deviceId, {
    required int listLimit,
  }) => _guard(
    (type) => LedgerReadFailed(causeType: type),
    () => database.transaction(() async {
      final db = database;
      await _requireDevice(db, deviceId);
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
                ..limit(listLimit))
              .get();
      final openRows =
          await (db.select(db.assets)
                ..where(
                  (a) => a.deviceId.equals(deviceId) & a.status.isIn(_open),
                )
                ..orderBy(newestFirst)
                ..limit(listLimit))
              .get();
      final devices = await db.select(db.devices).get();
      final run = devices.length == 1
          ? await (db.select(db.runs)
                  ..where((r) => r.endedAt.isNotNull())
                  ..orderBy([(r) => OrderingTerm.desc(r.id)])
                  ..limit(1))
                .getSingleOrNull()
          : null;
      final completed = run != null && run.stopReason == null;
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
        lastCompletedRun: completed
            ? DateTime.fromMillisecondsSinceEpoch(run.endedAt!)
            : null,
        lastRunCompleted: completed,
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
Future<T> _guard<T>(
  LedgerException Function(String causeType) failure,
  Future<T> Function() body,
) async {
  try {
    return await body();
  } on LedgerException {
    rethrow;
  } on Object catch (cause, stack) {
    Error.throwWithStackTrace(failure(cause.runtimeType.toString()), stack);
  }
}
