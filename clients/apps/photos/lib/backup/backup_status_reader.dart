import 'dart:async';

import 'package:drift/drift.dart';

import 'backup_ledger.dart';
import 'ledger_database.dart';
import 'ledger_upload_state_store.dart' show ItemKeyCodec;
import 'library_items.dart';

/// What the ledger knows about one device's backup, read in one transaction (mobile-apps 18.1b).
///
/// Counts and lists are of items, one per photo or video of the library (see [LibraryItems]):
/// a Live Photo is one. The lists hold the newest items only, at most the requested limit, each
/// as the part that decides its state; the counts are of everything.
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
    this.mixedUpShared = 0,
    this.tooLarge = 0,
    this.tooLargeRows = const [],
    this.withoutEdit = 0,
    this.withoutEditRows = const [],
    this.parts = const {},
    this.leftOutByPerson = 0,
    this.leftOutByPersonRows = const [],
    this.queuedPhotos = 0,
  });

  /// The [queued] items that are not videos.
  final int queuedPhotos;

  /// Items of shared albums that wait because they could not be read.
  final int unreadShared;

  /// Those of [unreadShared] for which the phone hands out another item's file. They are not in
  /// [openRows].
  final int mixedUpShared;

  /// Every part of the listed items, by library id.
  final Map<String, List<AssetRow>> parts;

  /// Every item the ledger holds for the device.
  final int total;

  /// Items that are backed up.
  final int done;

  /// Items with a part that failed and waits for a manual retry.
  final int failed;

  /// Items that will be sent: a part is `pending`, or in flight in a run that is no longer going.
  final int queued;

  /// Items with a part the engine left out (`skipped`) and will not send by itself.
  final int leftOut;

  /// The newest failed items, at most the requested limit.
  final List<AssetRow> failedRows;

  /// The newest items that wait or were left out, too large ones apart, at most the requested limit.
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

  /// Items backed up as their original while the edit is not (they count as [done]).
  final int withoutEdit;

  /// A part of each of the newest of them, at most the requested limit.
  final List<AssetRow> withoutEditRows;

  /// Items the person chose to leave out (they count in [leftOut]).
  final int leftOutByPerson;

  /// A part of each of the newest of them, at most the requested limit.
  final List<AssetRow> leftOutByPersonRows;

  /// Items that are not backed up.
  int get notBackedUp => queued + leftOut;
}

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
    required bool includeVideos,
  }) => _guard(
    (type) => LedgerReadFailed(causeType: type),
    () => database.transaction(() async {
      final db = database;
      await _requireDevice(db, deviceId);
      final limit = listLimit.clamp(0, photosBackupMaxListRows);
      final counts = await db.countItems(
        deviceId,
        includeVideos: includeVideos,
      );
      final videos = await db.countWaitingVideos(
        deviceId,
        includeVideos: includeVideos,
      );
      final listed = <Set<PartState>, List<String>>{};
      for (final states in const [
        {PartState.failed},
        {PartState.waiting, PartState.leftOut},
        // Their own limit: however much else waits, these are named.
        {PartState.tooLarge},
      ]) {
        listed[states] = await db.newestItems(
          deviceId,
          states,
          limit: limit,
          includeVideos: includeVideos,
        );
      }
      final originals =
          await (db.select(db.assets)
                ..where(
                  (a) =>
                      a.deviceId.equals(deviceId) &
                      a.status.equals('done') &
                      a.originalOnly.equals(true) &
                      // Set while the item is deleted or no longer chosen.
                      a.lastProblem.isNull(),
                )
                ..orderBy([(a) => OrderingTerm.desc(a.takenAt)]))
              .get();
      final chosen =
          await (db.select(db.assets)
                ..where(
                  (a) =>
                      a.deviceId.equals(deviceId) &
                      a.status.equals('skipped') &
                      a.lastProblem.equals(BackupLedger.leftOutByPerson),
                )
                ..orderBy([(a) => OrderingTerm.desc(a.takenAt)]))
              .get();
      // One row for each item, however many of its parts were left out.
      final left = {for (final row in chosen) row.localId: row}.values.toList();
      final unread = await unreadSharedIds(deviceId);
      final mixedUp = await mixedUpSharedIds(deviceId);
      final parts = await db.itemParts(deviceId, {
        for (final ids in listed.values) ...ids,
        ...unread,
      });
      // One that also has a failed part is counted there.
      final unreadWaiting = unread.where(
        (id) => !parts[id]!.any(
          (row) =>
              partState(row, includeVideos: includeVideos) == PartState.failed,
        ),
      );
      // Each listed item as the first part that stands as the item does.
      List<AssetRow> rows(List<String> ids) => [
        for (final id in ids)
          parts[id]!.reduce(
            (worst, row) =>
                partState(row, includeVideos: includeVideos).index >
                    partState(worst, includeVideos: includeVideos).index
                ? row
                : worst,
          ),
      ];
      final [failedRows, openRows, tooLargeRows] = listed.values
          .map(rows)
          .toList();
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
      int of(PartState state) => counts[state] ?? 0;
      return LedgerStatusSnapshot(
        total: counts.values.fold(0, (a, b) => a + b),
        done: of(PartState.backedUp),
        failed: of(PartState.failed),
        leftOut: of(PartState.leftOut) + of(PartState.tooLarge),
        queued: of(PartState.waiting),
        queuedPhotos: of(PartState.waiting) - videos,
        failedRows: failedRows,
        openRows: [
          for (final row in openRows)
            if (!mixedUp.contains(row.localId) &&
                !left.any((l) => l.localId == row.localId))
              row,
        ],
        parts: {
          ...parts,
          ...await db.itemParts(deviceId, {
            for (final row in left.take(limit)) row.localId,
          }),
        },
        leftOutByPerson: left.length,
        leftOutByPersonRows: left.take(limit).toList(),
        lastCompletedRun: lastGood == null
            ? null
            : DateTime.fromMillisecondsSinceEpoch(lastGood.endedAt!),
        lastRunCompleted:
            latest != null &&
            latest.endedAt != null &&
            latest.stopReason == null,
        storagePause: await storagePause(deviceId),
        unreadShared: unreadWaiting.length,
        mixedUpShared: unreadWaiting.where(mixedUp.contains).length,
        tooLarge: of(PartState.tooLarge),
        withoutEdit: originals.length,
        withoutEditRows: originals.take(limit).toList(),
        tooLargeRows: tooLargeRows,
      );
    }),
  );

  /// The parts of [deviceId] that have failed or are too large: what stands against their item
  /// whether or not a run gives them a turn.
  Future<List<AssetRow>> partsStandingAgainst(
    String deviceId, {
    required bool includeVideos,
  }) => _guard((type) => LedgerReadFailed(causeType: type), () async {
    final rows =
        await (database.select(database.assets)..where(
              (a) =>
                  a.deviceId.equals(deviceId) &
                  a.status.isIn(const ['failed', 'skipped']),
            ))
            .get();
    return [
      for (final row in rows)
        if (partState(row, includeVideos: includeVideos).index >=
            PartState.tooLarge.index)
          row,
    ];
  });

  /// How many items only wait for the [delivered] parts to be confirmed.
  Future<int> sentItems(
    String deviceId,
    Iterable<String> delivered, {
    required bool includeVideos,
  }) => _guard(
    (type) => LedgerReadFailed(causeType: type),
    () => database.countDelivered(deviceId, {
      for (final key in delivered) ItemKeyCodec.decode(key),
    }, includeVideos: includeVideos),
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

  /// Puts every failed part of [deviceId] back to `pending` with a fresh attempt count and no
  /// problem, and returns how many items had one. With videos off a Live Photo's video is not
  /// sent, so it counts for nothing and is left as it is.
  ///
  /// Only rows that are `failed` at that moment: a row that was edited, sent or retried since
  /// the screen was drawn is not `failed` and is left alone, so a stale or repeated call moves
  /// nothing. Nothing else about a row changes (its hash, upload, Files link, any wait and
  /// every other device's rows stay), and no folder, privacy or storage state is touched.
  Future<int> retryFailed(
    String deviceId, {
    required bool includeVideos,
  }) async {
    final count = await _guard(
      (type) => LedgerWriteFailed(causeType: type),
      () => database.transaction(() async {
        final db = database;
        await _requireDevice(db, deviceId);
        Expression<bool> failed($AssetsTable a) {
          final any = a.deviceId.equals(deviceId) & a.status.equals('failed');
          return includeVideos
              ? any
              : any & a.resource.equals('paired_video').not();
        }

        final items =
            await (db.selectOnly(db.assets, distinct: true)
                  ..addColumns([db.assets.localId])
                  ..where(failed(db.assets)))
                .get();
        await (db.update(db.assets)..where(failed)).write(
          const AssetsCompanion(
            status: Value('pending'),
            attempts: Value(0),
            lastProblem: Value(null),
          ),
        );
        return items.length;
      }),
    );
    _retries.add(deviceId);
    return count;
  }
}

final _retries = StreamController<String>.broadcast(sync: true);

/// The device whose failed items were just put back, for a run that goes meanwhile: the Backup
/// screen writes through its own connection to the ledger.
Stream<String> get backupRetries => _retries.stream;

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
