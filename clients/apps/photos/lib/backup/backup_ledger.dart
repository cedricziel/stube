import 'dart:convert';

import 'package:drift/drift.dart';
import 'package:sqlite3/sqlite3.dart' show SqliteException;

import 'account_scope.dart';
import 'asset_model.dart';
import 'backup_problem.dart' show StorageScope;
import 'ledger_database.dart';
import 'ledger_errors.dart';
import 'library_source.dart' show namesSharedAlbum;

export 'account_scope.dart';
export 'asset_model.dart';
export 'ledger_database.dart' show AssetRow, DeviceRow, RunRow, ledgerStatuses;
export 'ledger_errors.dart';

/// A link to the Files entry [fileId] that the server lost, and whether what it held can be
/// sent again.
typedef LostLink = ({AssetKey key, String fileId, bool sendable});

/// Whether [row] came from shared albums of which none is in [ticked] any more, so that nothing
/// of it may be sent (mobile-apps A37).
bool fromUntickedAlbum(AssetRow row, Set<String>? ticked) {
  final albums = row.sharedAlbumIds;
  if (albums == null) return false;
  if (ticked == null) return true;
  return !(jsonDecode(albums) as List<Object?>).whereType<String>().any(
    (id) => namesSharedAlbum(ticked, id),
  );
}

/// The version of a library item and its hashed content that a row stands for: a long upload
/// carries it and passes it to the writes that end the upload, so a row that was replaced
/// meanwhile (an edit scanned, the row released and staged again) is refused instead of being
/// moved on or finished by the old run.
final class AssetGeneration {
  /// The generation of a row modified at [modifiedAt] (milliseconds, UTC) whose content has
  /// [blake3] and [size].
  const AssetGeneration({
    required this.modifiedAt,
    required this.blake3,
    required this.size,
  });

  /// `modified_at` of the row.
  final int modifiedAt;

  /// The fresh hash.
  final String blake3;

  /// The fresh size.
  final int size;

  @override
  bool operator ==(Object other) =>
      other is AssetGeneration &&
      other.modifiedAt == modifiedAt &&
      other.blake3 == blake3 &&
      other.size == size;

  @override
  int get hashCode => Object.hash(modifiedAt, blake3, size);

  @override
  String toString() => 'AssetGeneration';
}

/// A pause because the server said a store is full (507): which one, and when to look again.
final class StoragePause {
  /// A pause for the full storage of [scope] until [recheckAt].
  const StoragePause(this.scope, this.recheckAt);

  /// The exhausted quota level.
  final StorageScope scope;

  /// The first moment a scheduled run may try again.
  final DateTime recheckAt;

  @override
  String toString() => 'StoragePause';
}

/// The generation of a row, or null while it has no fresh hash.
extension AssetRowGeneration on AssetRow {
  /// What a long operation on this row must still find when it ends.
  AssetGeneration? get generation {
    final hash = blake3;
    final bytes = size;
    return hash == null || bytes == null
        ? null
        : AssetGeneration(modifiedAt: modifiedAt, blake3: hash, size: bytes);
  }
}

/// What [BackupLedger.adoptContinuedFile] did.
enum AdoptOutcome {
  /// The resource is `done`, linked to the file.
  adopted,

  /// The row was in another state, of another version or already linked: left as it is.
  kept,

  /// The device's folder is not the one asked for: nothing written.
  folderNotBound,
}

/// The device's record of what is backed up (mobile-apps D6), for one
/// [AccountScope].
///
/// The caller supplies the [QueryExecutor] and so chooses the file, normally
/// inside the account's own folder. The app opens an account's existing file with
/// `openExistingBackupLedger` (`ledger_file.dart`), which never creates one. A ledger
/// never answers for another account: a device row must match [scope], and
/// there is no query across scopes. Every asset write first checks that its
/// device is registered here, so an asset row always belongs to this account.
///
/// Drift's generated row classes (`DeviceRow`, `AssetRow`, `RunRow`) print their
/// field values in `toString`; do not log them. The ledger's own exceptions and
/// keys print fixed codes only.
final class BackupLedger {
  BackupLedger._(this.scope, this._db);

  /// The server and account this ledger answers for.
  final AccountScope scope;
  final LedgerDatabase _db;

  /// Opens (creating on first use) the ledger on [executor].
  ///
  /// Throws [LedgerSchemaTooNew] when the file was written by a newer app and
  /// [LedgerScopeMismatch] when it already holds a device of another scope; any
  /// driver or executor failure (also while migrating) becomes a
  /// [LedgerReadFailed]. The executor is closed on every failure path and the
  /// file is left untouched.
  static Future<BackupLedger> open(
    QueryExecutor executor,
    AccountScope scope,
  ) async {
    final db = LedgerDatabase(executor);
    try {
      final foreign = await _mapDriverErrors(
        () =>
            (db.select(db.devices)
                  ..where(
                    (d) =>
                        d.server.equals(scope.server).not() |
                        d.account.equals(scope.account).not(),
                  )
                  ..limit(1))
                .getSingleOrNull(),
        (type) => LedgerReadFailed(causeType: type),
      );
      if (foreign != null) throw const LedgerScopeMismatch();
    } on Object {
      try {
        await db.close();
      } on Object {
        // The original failure is the one to report.
      }
      rethrow;
    }
    return BackupLedger._(scope, db);
  }

  /// The underlying database, for sibling ledger code and tests.
  LedgerDatabase get database => _db;

  /// Records a device of [owner]; refuses one of another server or account.
  Future<DeviceRow> registerDevice({
    required String id,
    required AccountScope owner,
    required String household,
    required String name,
    required DateTime createdAt,
    String? rootFolderId,
  }) async {
    if (owner != scope) {
      throw const LedgerScopeMismatch();
    }
    final row = DevicesCompanion.insert(
      id: id,
      server: owner.server,
      account: owner.account,
      household: household,
      name: name,
      rootFolderId: Value(rootFolderId),
      createdAt: createdAt.toUtc().millisecondsSinceEpoch,
    );
    return _tx(() async {
      await _db.into(_db.devices).insert(row);
      return (_db.select(
        _db.devices,
      )..where((d) => d.id.equals(id))).getSingle();
    });
  }

  /// Every device of this ledger's scope, oldest first.
  Future<List<DeviceRow>> devices() => _read(
    () => (_db.select(
      _db.devices,
    )..orderBy([(d) => OrderingTerm.asc(d.createdAt)])).get(),
  );

  /// Records the Files folder of [deviceId] (`stube:files:folder:<uuid>` of
  /// `Photos/<device name>`), the one folder its backup creates files in. A device the
  /// ledger does not hold is [LedgerUnknownDevice].
  ///
  /// Only while the device has no folder yet: `false`, and nothing written, when another call
  /// bound one first, so a folder is never swapped under rows that were linked into it.
  Future<bool> bindRootFolder(String deviceId, String folderId) => _tx(
    () async {
      await _requireDevice(deviceId);
      final bound =
          await (_db.update(_db.devices)
                ..where((d) => d.id.equals(deviceId) & d.rootFolderId.isNull()))
              .write(DevicesCompanion(rootFolderId: Value(folderId)));
      return bound == 1;
    },
  );

  /// Gives [deviceId] the name [name], the one its Files folder is renamed to. A device the
  /// ledger does not hold is [LedgerUnknownDevice].
  Future<void> renameDevice(String deviceId, String name) {
    if (name.trim().isEmpty) throw ArgumentError.value(name, 'name', 'empty');
    return _tx(() async {
      await _requireDevice(deviceId);
      await (_db.update(_db.devices)..where((d) => d.id.equals(deviceId)))
          .write(DevicesCompanion(name: Value(name)));
    });
  }

  /// Points [deviceId] at a new Files folder because the old one, [expectedOld], is gone, and
  /// drops every link into the old folder: each resource of the device loses its Files entry
  /// (`file_id`, name, content hash, size), so no later same-content hash can be taken for a
  /// backup that no longer exists, and the ones that were `done` become `pending` with
  /// attempts and hash cleared so the next run sends them again. Every other status, an
  /// upload in progress (URL, key, content) and a `skipped` verdict stay as they are. One
  /// transaction: the folder and the rows change together or not at all.
  ///
  /// Only if the device still names [expectedOld] as its folder: a call that arrives after
  /// another one already rebound the device changes nothing and returns `null`. Otherwise the
  /// number of resources made `pending`.
  Future<int?> replaceRootFolder(
    String deviceId,
    String folderId, {
    required String? expectedOld,
  }) => _tx(() async {
    final device = await (_db.select(
      _db.devices,
    )..where((d) => d.id.equals(deviceId))).getSingleOrNull();
    if (device == null) throw const LedgerUnknownDevice();
    if (device.rootFolderId != expectedOld) return null;
    await (_db.update(_db.devices)..where((d) => d.id.equals(deviceId))).write(
      DevicesCompanion(rootFolderId: Value(folderId)),
    );
    final mine = _db.update(_db.assets)
      ..where((a) => a.deviceId.equals(deviceId) & a.status.equals('done'));
    final requeued = await mine.write(
      const AssetsCompanion(
        status: Value('pending'),
        attempts: Value(0),
        lastProblem: Value(null),
        blake3: Value(null),
        size: Value(null),
      ),
    );
    await (_db.update(
      _db.assets,
    )..where((a) => a.deviceId.equals(deviceId))).write(
      const AssetsCompanion(
        fileId: Value(null),
        fileName: Value(null),
        fileBlake3: Value(null),
        fileSize: Value(null),
      ),
    );
    return requeued;
  });

  /// Forgets the Files folder [lost] of [deviceId], which the server no longer has, so that the
  /// next run makes one. A device that names another folder by now is left alone.
  Future<void> forgetRootFolder(String deviceId, String lost) => _tx(() async {
    await (_db.update(_db.devices)
          ..where((d) => d.id.equals(deviceId) & d.rootFolderId.equals(lost)))
        .write(const DevicesCompanion(rootFolderId: Value(null)));
  });

  /// Every resource of [deviceId] that has a Files link, in any state.
  Future<List<AssetRow>> linkedRows(String deviceId) => _read(() async {
    await _requireDevice(deviceId);
    return (_db.select(
      _db.assets,
    )..where((a) => a.deviceId.equals(deviceId) & a.fileId.isNotNull())).get();
  });

  /// Drops the links to Files entries the server no longer has (mobile-apps A38), in one
  /// transaction. A row that names another file by now is left alone. One that can be sent
  /// keeps its place and, if it was `done`, becomes `pending`. One that cannot is forgotten, so
  /// that it counts as new if the library holds it and it is covered again; work in flight
  /// only loses the link.
  Future<void> dropLostLinks(List<LostLink> lost) => _tx(() async {
    for (final (:key, :fileId, :sendable) in lost) {
      final row = await _byKey(key).getSingleOrNull();
      if (row == null || row.fileId != fileId) continue;
      if (!sendable && !_inFlight.contains(row.status)) {
        await (_db.delete(_db.assets)..where(
              (a) =>
                  a.deviceId.equals(key.deviceId) &
                  a.localId.equals(key.localId) &
                  a.resource.equals(key.resource),
            ))
            .go();
        continue;
      }
      const unlinked = AssetsCompanion(
        fileId: Value(null),
        fileName: Value(null),
        fileBlake3: Value(null),
        fileSize: Value(null),
      );
      await _update(
        key,
        row.status == 'done'
            ? unlinked.copyWith(
                status: const Value('pending'),
                attempts: const Value(0),
                lastProblem: const Value(null),
                retryNotBefore: const Value(null),
                blake3: const Value(null),
                size: const Value(null),
              )
            : unlinked,
      );
    }
  });

  /// Records what a scan of the library saw on [deviceId], newest first.
  ///
  /// A new resource becomes `pending`. A changed `modified_at` makes the
  /// resource `pending` again and clears everything derived from the old
  /// content (hash, size, upload URL and key, attempts, problem) but keeps the
  /// Files link, the evidence of an earlier backup. An unchanged resource is
  /// not written at all.
  Future<ScanSummary> recordScan(
    String deviceId,
    Iterable<ScannedResource> resources,
  ) => _tx(() async {
    await _requireDevice(deviceId);
    var added = 0, changed = 0, unchanged = 0;
    final due = <AssetKey>[];
    for (final r in resources) {
      final key = AssetKey(
        deviceId: deviceId,
        localId: r.localId,
        resource: r.resource,
      );
      final modifiedAt = r.modifiedAt.toUtc().millisecondsSinceEpoch;
      final takenAt = r.takenAt?.toUtc().millisecondsSinceEpoch;
      final row = await _byKey(key).getSingleOrNull();
      final shared = r.sharedAlbums.isEmpty
          ? null
          : jsonEncode(r.sharedAlbums.toList()..sort());
      // Where it comes from says nothing about its content, so it alone resets nothing.
      if (row != null && row.sharedAlbumIds != shared) {
        await _update(key, AssetsCompanion(sharedAlbumIds: Value(shared)));
      }
      // A shared item can get its date later, with no change of its modification.
      if (row != null && takenAt != null && row.takenAt != takenAt) {
        await _update(key, AssetsCompanion(takenAt: Value(takenAt)));
      }
      if (row == null) {
        await _db
            .into(_db.assets)
            .insert(
              AssetsCompanion.insert(
                localId: r.localId,
                resource: r.resource,
                deviceId: deviceId,
                modifiedAt: modifiedAt,
                status: 'pending',
                takenAt: Value(takenAt),
                sharedAlbumIds: Value(shared),
              ),
            );
        added++;
        due.add(key);
      } else if (row.modifiedAt == modifiedAt) {
        unchanged++;
        if (row.status == 'pending' || row.status == 'hashing') due.add(key);
      } else if (row.status == 'skipped' &&
          (row.lastProblem == leftOutByPerson ||
              row.lastProblem == leftOutAway)) {
        // An iPhone changes the date for a mere favorite: the choice stays.
        await _update(key, AssetsCompanion(modifiedAt: Value(modifiedAt)));
        unchanged++;
      } else {
        await _update(
          key,
          AssetsCompanion(
            status: const Value('pending'),
            modifiedAt: Value(modifiedAt),
            takenAt: Value(takenAt),
            size: const Value(null),
            blake3: const Value(null),
            uploadUrl: const Value(null),
            idemKey: const Value(null),
            uploadBlake3: const Value(null),
            uploadSize: const Value(null),
            attempts: const Value(0),
            lastProblem: const Value(null),
            retryNotBefore: const Value(null),
          ),
        );
        changed++;
        due.add(key);
      }
    }
    return ScanSummary(
      added: added,
      changed: changed,
      unchanged: unchanged,
      due: due,
    );
  });

  /// What [deviceId] has recorded of the items [localIds], resource by resource: the
  /// modification it had and whether it is backed up.
  Future<Map<String, Map<String, ({int modifiedAt, bool done})>>> recorded(
    String deviceId,
    List<String> localIds,
  ) => _read(() async {
    await _requireDevice(deviceId);
    final rows =
        await (_db.select(_db.assets)..where(
              (a) => a.deviceId.equals(deviceId) & a.localId.isIn(localIds),
            ))
            .get();
    final found = <String, Map<String, ({int modifiedAt, bool done})>>{};
    for (final row in rows) {
      (found[row.localId] ??= {})[row.resource] = (
        modifiedAt: row.modifiedAt,
        done: row.status == 'done',
      );
    }
    return found;
  });

  /// The hash of what Files holds of each backed-up photo and video of [deviceId], by the
  /// phone's id. An item that changed on the phone is left out until it is sent again.
  Future<Map<String, String>> uploadedHashes(String deviceId) =>
      _read(() async {
        await _requireDevice(deviceId);
        final rows =
            await (_db.select(_db.assets)..where(
                  (a) =>
                      a.deviceId.equals(deviceId) &
                      a.status.equals('done') &
                      a.resource.isIn(const ['photo', 'video']),
                ))
                .get();
        return {for (final row in rows) row.localId: ?row.fileBlake3};
      });

  /// The row for [key], or null; an unregistered device throws
  /// [LedgerUnknownDevice] like every other access.
  Future<AssetRow?> asset(AssetKey key) => _read(() async {
    await _requireDevice(key.deviceId);
    return _byKey(key).getSingleOrNull();
  });

  /// `pending` to `hashing`. The fresh hash is dropped, so [markUploading] and
  /// [markLinking] need a new [recordHash], also after a crash mid-hashing; a
  /// stored upload (URL, key and the content it belongs to) is kept for
  /// [recordHash] to judge.
  Future<void> markHashing(AssetKey key) => _transition(
    key,
    'hashing',
    const AssetsCompanion(blake3: Value(null), size: Value(null)),
  );

  /// The problem of a resource the person chose to leave out of the backup.
  static const String leftOutByPerson = 'left-out-by-you';

  /// [leftOutByPerson] while the last whole pass did not list the item: deleted, or no
  /// longer chosen. It is neither listed nor counted while it is away.
  static const String leftOutAway = 'left-out-away';

  /// The problem of a resource whose person asked for its original instead of the edit,
  /// followed by `.` and the reason it last waited, when there is one.
  static const String originalChosen = 'original-chosen';

  /// Whether a row with [problem] is to be sent as its original.
  static bool isOriginalChosen(String? problem) =>
      problem == originalChosen ||
      (problem?.startsWith('$originalChosen.') ?? false);

  /// Why a row with [problem] waited, without the choice of the original kept before it.
  static String? waitReason(String? problem) => problem == originalChosen
      ? null
      : problem != null && isOriginalChosen(problem)
      ? problem.substring(originalChosen.length + 1)
      : problem;

  // [reason] behind the choice, within the 64 characters of a code: the end of a long system
  // error says more than its start.
  static String _chosenWaiting(String? reason) {
    if (reason == null) return originalChosen;
    final whole = '$originalChosen.$reason';
    if (whole.length <= 64) return whole;
    final colon = whole.indexOf(':') + 1;
    return whole.substring(0, colon) +
        whole.substring(whole.length - (64 - colon));
  }

  // Waits that are about the item itself, not about the connection or the free space: each
  // one is counted, so that after [maxAttempts] the person can be offered a way past it.
  static const _itemWaits = {
    'original-icloud',
    'original-edit',
    'original-unavailable',
  };

  static bool _isItemWait(String? problem) =>
      _itemWaits.contains(problem?.split(':').first);

  /// Leaves every part of [localId] that is not backed up out of the backup, until
  /// [takeBack].
  Future<void> leaveOut(String deviceId, String localId) => _tx(() async {
    await _setParts(
      deviceId,
      localId,
      (row) => row.status == 'pending' || row.status == 'hashing',
      const AssetsCompanion(
        status: Value('skipped'),
        lastProblem: Value(leftOutByPerson),
        retryNotBefore: Value(null),
      ),
    );
  });

  /// Puts what the person left out of [localId] back in the backup.
  Future<void> takeBack(String deviceId, String localId) => _tx(() async {
    await _setParts(
      deviceId,
      localId,
      (row) =>
          row.status == 'skipped' &&
          (row.lastProblem == leftOutByPerson ||
              row.lastProblem == leftOutAway),
      const AssetsCompanion(
        status: Value('pending'),
        lastProblem: Value(null),
        attempts: Value(0),
      ),
    );
  });

  /// Sends the untouched resource of a waiting row instead of its edit.
  Future<void> chooseOriginal(AssetKey key) => _tx(() async {
    final row = await _require(key);
    if (row.status != 'pending' && row.status != 'hashing') return;
    await _update(
      key,
      const AssetsCompanion(
        lastProblem: Value(originalChosen),
        attempts: Value(0),
        retryNotBefore: Value(null),
      ),
    );
  });

  Future<void> _setParts(
    String deviceId,
    String localId,
    bool Function(AssetRow row) which,
    AssetsCompanion values,
  ) async {
    final rows =
        await (_db.select(_db.assets)..where(
              (a) => a.deviceId.equals(deviceId) & a.localId.equals(localId),
            ))
            .get();
    for (final row in rows.where(which)) {
      await _update(
        AssetKey(
          deviceId: deviceId,
          localId: row.localId,
          resource: row.resource,
        ),
        values,
      );
    }
  }

  /// Says why a `hashing` row's original is waited for, or with null that there is no reason
  /// of its own. A wait fails nothing; one about the item itself is counted. A choice of the
  /// original is kept over it. A row in any other state is left alone.
  Future<void> noteWaiting(AssetKey key, String? problem) {
    final code = problem == null ? null : requireProblemCode(problem);
    return _tx(() async {
      final row = await _require(key);
      if (row.status != 'hashing') return;
      await _update(
        key,
        AssetsCompanion(
          lastProblem: Value(
            isOriginalChosen(row.lastProblem) ? _chosenWaiting(code) : code,
          ),
          attempts: _isItemWait(code)
              ? Value(row.attempts + 1)
              : const Value.absent(),
        ),
      );
    });
  }

  /// The problem of a shared-album item that could not be read and waits (mobile-apps A37).
  static const String sharedUnreadable = 'shared-unreadable';

  /// The problem of a shared-album item for which the phone hands out another item's file
  /// (mobile-apps A43). It waits like [sharedUnreadable].
  static const String sharedMixedUp = 'shared-mixed-up';

  /// Whether [problem] is that of a shared item that waits.
  static bool isSharedWait(String? problem) =>
      problem == sharedUnreadable || problem == sharedMixedUp;

  /// Puts a shared-album resource that could not be read back to `pending`, to be tried again
  /// after a wait that doubles from 15 minutes to at most a day. It is never given up; the
  /// count of waits is cleared once it is read ([recordHash]). One the phone [mixedUp] waits a
  /// day at once: it gives the same file until the phone's own copy changes.
  Future<void> holdShared(
    AssetKey key, {
    required DateTime now,
    bool mixedUp = false,
  }) => _tx(() async {
    final row = await _require(key);
    if (row.status != 'pending' && row.status != 'hashing') return;
    final problem = mixedUp ? sharedMixedUp : sharedUnreadable;
    final waits = row.lastProblem == problem ? row.attempts + 1 : 1;
    const longest = Duration(days: 1);
    final doubled = mixedUp || waits > 8
        ? longest
        : const Duration(minutes: 15) * (1 << (waits - 1));
    final wait = doubled > longest ? longest : doubled;
    await _update(
      key,
      AssetsCompanion(
        status: const Value('pending'),
        blake3: const Value(null),
        size: const Value(null),
        attempts: Value(waits),
        lastProblem: Value(problem),
        retryNotBefore: Value(now.add(wait).toUtc().millisecondsSinceEpoch),
      ),
    );
  });

  /// The other shared-album items that [blake3] is recorded for, as what they hold in Files or
  /// are about to send, though they were taken at another time than the item of [key]. iOS can
  /// hand out one shared item's file for another (mobile-apps A43), so at most one of them is
  /// right. Items whose time is unknown, or the same, are no sign of that.
  Future<List<AssetRow>> sharedWithSameBytes(AssetKey key, String blake3) =>
      _read(() async {
        final row = await _require(key);
        final takenAt = row.takenAt;
        if (takenAt == null || row.sharedAlbumIds == null) return const [];
        return (_db.select(_db.assets)..where(
              (a) =>
                  _sharedAndDated(a, key.deviceId) &
                  a.localId.equals(key.localId).not() &
                  a.takenAt.equals(takenAt).not() &
                  (a.fileBlake3.equals(blake3) | a.blake3.equals(blake3)),
            ))
            .get();
      });

  /// The local ids of the backed-up shared-album items of [deviceId] that hold the same bytes
  /// as one taken at another time.
  Future<Set<String>> sharedMixups(String deviceId) => _read(() async {
    final rows =
        await (_db.select(_db.assets)..where(
              (a) =>
                  _sharedAndDated(a, deviceId) &
                  a.status.equals('done') &
                  a.fileBlake3.isNotNull(),
            ))
            .get();
    final sharing = <String, List<AssetRow>>{};
    for (final row in rows) {
      (sharing[row.fileBlake3!] ??= []).add(row);
    }
    return {
      for (final group in sharing.values)
        if ({for (final row in group) row.takenAt}.length > 1)
          for (final row in group) row.localId,
    };
  });

  Expression<bool> _sharedAndDated($AssetsTable a, String deviceId) =>
      a.deviceId.equals(deviceId) &
      a.sharedAlbumIds.isNotNull() &
      a.takenAt.isNotNull();

  /// Has the backed-up shared items [localIds] read again. Their Files links stay until a read
  /// says whether they are theirs.
  Future<void> readSharedAgain(String deviceId, Set<String> localIds) =>
      _tx(() async {
        for (final localId in localIds) {
          await _setParts(
            deviceId,
            localId,
            (row) => row.status == 'done' && row.sharedAlbumIds != null,
            const AssetsCompanion(
              status: Value('pending'),
              blake3: Value(null),
              size: Value(null),
              attempts: Value(0),
              lastProblem: Value(null),
              retryNotBefore: Value(null),
            ),
          );
        }
      });

  /// Forgets the Files link of a row being read whose file turned out to hold another item's
  /// bytes: nothing of this item is backed up, and it is sent under its own name. The file
  /// itself stays in Files.
  Future<void> dropWrongLink(AssetKey key) => _tx(() async {
    final row = await _require(key);
    if (row.status != 'hashing') {
      throw LedgerInvalidTransition(from: row.status, to: 'hashing');
    }
    await _update(
      key,
      const AssetsCompanion(
        fileId: Value(null),
        fileName: Value(null),
        fileBlake3: Value(null),
        fileSize: Value(null),
      ),
    );
  });

  /// Drops the resources of [deviceId] that wait as [holdShared] left them and whose asset
  /// [keep] does not want. One with a Files link stays.
  Future<void> dropSharedWaiting(
    String deviceId, {
    required bool Function(String localId) keep,
  }) => _tx(() async {
    final waiting = await (_db.select(
      _db.assets,
    )..where(_waitsShared(deviceId))).get();
    for (final row in waiting) {
      if (keep(row.localId)) continue;
      await (_db.delete(_db.assets)..where(
            (a) =>
                a.deviceId.equals(deviceId) &
                a.localId.equals(row.localId) &
                a.resource.equals(row.resource),
          ))
          .go();
    }
  });

  /// Settles the resources of [deviceId] that wait or failed and are [gone] from the phone:
  /// they would wait forever. One that was never sent is forgotten. One changed after it was
  /// sent is `done` again with what Files holds of it. Either is new or changed to a scan that
  /// finds it again. One with an upload or a [holdShared] wait stays.
  Future<void> dropUnlisted(
    String deviceId, {
    required bool Function(AssetRow row) gone,
  }) => _tx(() async {
    final waiting =
        await (_db.select(_db.assets)..where(
              (a) =>
                  a.deviceId.equals(deviceId) &
                  a.status.isIn(const ['pending', 'hashing', 'failed']) &
                  a.uploadUrl.isNull(),
            ))
            .get();
    for (final row in waiting) {
      if (isSharedWait(row.lastProblem) || !gone(row)) continue;
      if (row.fileId != null) {
        if (row.fileBlake3 == null || row.fileSize == null) continue;
        await _update(
          AssetKey(
            deviceId: deviceId,
            localId: row.localId,
            resource: row.resource,
          ),
          AssetsCompanion(
            status: const Value('done'),
            // No item has this date (an unknown one is 0), so one that comes back counts as
            // changed.
            modifiedAt: const Value(-1),
            blake3: Value(row.fileBlake3),
            size: Value(row.fileSize),
            attempts: const Value(0),
            lastProblem: const Value(null),
            retryNotBefore: const Value(null),
          ),
        );
        continue;
      }
      await (_db.delete(_db.assets)..where(
            (a) =>
                a.deviceId.equals(deviceId) &
                a.localId.equals(row.localId) &
                a.resource.equals(row.resource),
          ))
          .go();
    }
  });

  /// Whether [deviceId] has a resource waiting as [holdShared] left it.
  Future<bool> hasSharedWaiting(String deviceId) => _read(() async {
    final query = _db.select(_db.assets)
      ..where(_waitsShared(deviceId))
      ..limit(1);
    return (await query.get()).isNotEmpty;
  });

  /// The local ids of the shared-album items of [deviceId] that wait because they could not be
  /// read.
  Future<Set<String>> unreadSharedIds(String deviceId) => _read(() async {
    final query = _db.select(_db.assets)..where(_waitsShared(deviceId));
    return {for (final row in await query.get()) row.localId};
  });

  /// Those of [unreadSharedIds] for which the phone hands out another item's file.
  Future<Set<String>> mixedUpSharedIds(String deviceId) => _read(() async {
    final query = _db.select(_db.assets)
      ..where(
        (a) => _waitsShared(deviceId)(a) & a.lastProblem.equals(sharedMixedUp),
      );
    return {for (final row in await query.get()) row.localId};
  });

  /// How many of the items [unreadSharedIds] names each shared album holds, by album id.
  Future<Map<String, int>> unreadSharedByAlbum(String deviceId) => _read(
    () async {
      final query = _db.select(_db.assets)..where(_waitsShared(deviceId));
      final items = <String, Set<String>>{};
      for (final row in await query.get()) {
        final albums = row.sharedAlbumIds;
        if (albums == null) continue;
        for (final id in jsonDecode(albums) as List<Object?>) {
          (items[id! as String] ??= {}).add(row.localId);
        }
      }
      return {for (final entry in items.entries) entry.key: entry.value.length};
    },
  );

  Expression<bool> Function($AssetsTable) _waitsShared(String deviceId) =>
      (a) =>
          a.deviceId.equals(deviceId) &
          a.status.isIn(const ['pending', 'hashing']) &
          a.lastProblem.isIn(const [sharedUnreadable, sharedMixedUp]) &
          a.fileId.isNull();

  /// `hashing`, `uploading` or `linking` back to `pending` for a resource whose staged copy nobody holds
  /// any more (a handover that failed, a run that died after [recordHash] and before the copy
  /// was accepted, or an accepted copy that was lost): the fresh hash and size are dropped, no attempt is counted, and a stored
  /// upload is kept for [recordHash] to judge. [markHashing] and a new read follow.
  ///
  /// With [ifGeneration] the release happens only for that generation of the row; another one
  /// throws [LedgerRowReplaced] and nothing is written.
  Future<void> releaseHash(AssetKey key, {AssetGeneration? ifGeneration}) =>
      _transition(
        key,
        'pending',
        const AssetsCompanion(blake3: Value(null), size: Value(null)),
        ifGeneration: ifGeneration,
      );

  /// Puts a row back to `pending` for the pass that hashed it, and only for it: when the row is
  /// still `hashing` with [ifGeneration] (its modification, hash and size) the fresh hash and
  /// size are dropped and the answer is true; a row that is absent, in any other state or of
  /// another generation (another writer's, an upload that took it, a scan that replaced it)
  /// is left exactly as it is and the answer is false.
  Future<bool> releaseIfHashing(
    AssetKey key, {
    required AssetGeneration ifGeneration,
  }) => _tx(() async {
    final row = await _byKey(key).getSingleOrNull();
    if (row == null ||
        row.status != 'hashing' ||
        row.generation != ifGeneration) {
      return false;
    }
    await _update(
      key,
      const AssetsCompanion(
        status: Value('pending'),
        blake3: Value(null),
        size: Value(null),
        retryNotBefore: Value(null),
      ),
    );
    return true;
  });

  /// Stores the fresh hash and size of the content read while `hashing`.
  ///
  /// A stored upload stays only when it belongs to exactly this content;
  /// otherwise its URL, key and content identity are dropped, so a changed file
  /// never resumes the old upload.
  Future<void> recordHash(
    AssetKey key, {
    required String blake3,
    required int size,
    bool originalOnly = false,
  }) => _tx(() async {
    final row = await _require(key);
    if (row.status != 'hashing') {
      throw LedgerInvalidTransition(from: row.status, to: 'hashing');
    }
    final sameUpload = row.uploadBlake3 == blake3 && row.uploadSize == size;
    // Read at last: the upload has its full number of attempts.
    final waited =
        isSharedWait(row.lastProblem) ||
        isOriginalChosen(row.lastProblem) ||
        _isItemWait(row.lastProblem);
    await _update(
      key,
      AssetsCompanion(
        attempts: waited ? const Value(0) : const Value.absent(),
        lastProblem: waited ? const Value(null) : const Value.absent(),
        retryNotBefore: waited ? const Value(null) : const Value.absent(),
        blake3: Value(blake3),
        size: Value(size),
        originalOnly: Value(originalOnly),
        uploadUrl: sameUpload ? const Value.absent() : const Value(null),
        idemKey: sameUpload ? const Value.absent() : const Value(null),
        uploadBlake3: sameUpload ? const Value.absent() : const Value(null),
        uploadSize: sameUpload ? const Value.absent() : const Value(null),
      ),
    );
  });

  /// The problem of a `done` row without its edit whose item the last whole pass did not
  /// list: deleted, or no longer chosen. It is not named while it is away.
  static const String editOutOfBackup = 'edit-out-of-backup';

  /// Sets or lifts [editOutOfBackup] on every `done` row without its edit, by what a whole
  /// pass [listed].
  Future<void> noteListedWithoutEdit(
    String deviceId, {
    required bool Function(AssetRow row) listed,
  }) => _tx(() async {
    final rows =
        await (_db.select(_db.assets)..where(
              (a) =>
                  a.deviceId.equals(deviceId) &
                  a.status.equals('done') &
                  a.originalOnly.equals(true),
            ))
            .get();
    for (final row in rows) {
      final problem = listed(row) ? null : editOutOfBackup;
      if (row.lastProblem == problem) continue;
      await _update(
        AssetKey(
          deviceId: deviceId,
          localId: row.localId,
          resource: row.resource,
        ),
        AssetsCompanion(lastProblem: Value(problem)),
      );
    }
  });

  /// Sets [leftOutAway] on the rows left out whose item a whole pass did not list, and lifts
  /// it from those it [listed] again.
  Future<void> noteListedLeftOut(
    String deviceId, {
    required bool Function(AssetRow row) listed,
  }) => _tx(() async {
    final rows =
        await (_db.select(_db.assets)..where(
              (a) =>
                  a.deviceId.equals(deviceId) &
                  a.status.equals('skipped') &
                  a.lastProblem.isIn(const [leftOutByPerson, leftOutAway]),
            ))
            .get();
    for (final row in rows) {
      final problem = listed(row) ? leftOutByPerson : leftOutAway;
      if (row.lastProblem == problem) continue;
      await _update(
        AssetKey(
          deviceId: deviceId,
          localId: row.localId,
          resource: row.resource,
        ),
        AssetsCompanion(lastProblem: Value(problem)),
      );
    }
  });

  /// The edit of a row backed up without it did not arrive: it is not asked for before [until].
  Future<void> deferEdit(AssetKey key, DateTime until) => _tx(
    () => _update(
      key,
      AssetsCompanion(
        retryNotBefore: Value(until.toUtc().millisecondsSinceEpoch),
      ),
    ),
  );

  /// The edit of an item backed up without it can be read now: the `done` row goes back to
  /// `hashing` with its Files link, to be hashed and sent like any later edit.
  Future<void> reopenForEdit(AssetKey key) => _tx(() async {
    final row = await _require(key);
    if (row.status != 'done' || row.originalOnly != true) {
      throw LedgerInvalidTransition(from: row.status, to: 'hashing');
    }
    await _update(
      key,
      const AssetsCompanion(
        status: Value('hashing'),
        blake3: Value(null),
        size: Value(null),
        attempts: Value(0),
        lastProblem: Value(null),
      ),
    );
  });

  /// The edited version turned out to hold exactly what is linked: nothing is missing.
  Future<void> editIncluded(AssetKey key) => _tx(
    () => _update(key, const AssetsCompanion(originalOnly: Value(false))),
  );

  /// `hashing` to `uploading`; the content must have been hashed.
  ///
  /// With [ifGeneration] only for that generation of the row, else [LedgerRowReplaced]. With
  /// [ifFolder] only while the device still has that folder, checked in the same transaction
  /// after the row's own guards, else [LedgerFolderChanged] and nothing is written (a continued
  /// backup's handover that outlived a rebinding of the device).
  Future<void> markUploading(
    AssetKey key, {
    AssetGeneration? ifGeneration,
    String? ifFolder,
  }) => _transition(
    key,
    'uploading',
    const AssetsCompanion(),
    ifGeneration: ifGeneration,
    ifFolder: ifFolder,
  );

  /// `hashing` (the server already has the content) or `uploading` to
  /// `linking`.
  ///
  /// With [ifGeneration] only for that generation of the row, else [LedgerRowReplaced].
  Future<void> markLinking(AssetKey key, {AssetGeneration? ifGeneration}) =>
      _transition(
        key,
        'linking',
        const AssetsCompanion(),
        ifGeneration: ifGeneration,
      );

  /// `linking` to `done`, recording the Files entry and the content it holds
  /// (the row's fresh hash), and clearing the upload state and any earlier
  /// problem.
  ///
  /// With [ifGeneration] only for that generation of the row, else [LedgerRowReplaced].
  Future<void> markDone(
    AssetKey key, {
    required String fileId,
    required String fileName,
    AssetGeneration? ifGeneration,
    String? ifFolder,
  }) => _transition(
    key,
    'done',
    AssetsCompanion(
      fileId: Value(fileId),
      fileName: Value(fileName),
      uploadUrl: const Value(null),
      idemKey: const Value(null),
      uploadBlake3: const Value(null),
      uploadSize: const Value(null),
      lastProblem: const Value(null),
    ),
    ifGeneration: ifGeneration,
    ifFolder: ifFolder,
  );

  /// Records a resource whose content the folder [folderId] already holds, as `done` in one
  /// transaction (continuing the backup of an existing device folder, mobile-apps 17.2): the
  /// Files entry [fileId] named [fileName] holding [blake3] and [size], with the row's own hash
  /// and size the same, no attempt counted and no upload state. A row is never `hashing` or
  /// `linking` on the way, so nothing can be stranded there.
  ///
  /// Guarded by what the ledger holds when it writes, not by what the caller read earlier: the
  /// device must still have [folderId] as its folder ([AdoptOutcome.folderNotBound], nothing
  /// written, if not), and the row must be absent (made `done` with [takenAt]) or `pending` with
  /// no Files link and [modifiedAt] as its modification; any other row (active work, finished
  /// work, an earlier backup's link, another version of the item) is [AdoptOutcome.kept]
  /// untouched. A device the ledger does not hold is [LedgerUnknownDevice].
  Future<AdoptOutcome> adoptContinuedFile(
    AssetKey key, {
    required String folderId,
    required DateTime modifiedAt,
    DateTime? takenAt,
    required String blake3,
    required int size,
    required String fileId,
    required String fileName,
  }) => _tx(() async {
    if (!await _folderIsBound(key.deviceId, folderId)) {
      return AdoptOutcome.folderNotBound;
    }
    final modified = modifiedAt.toUtc().millisecondsSinceEpoch;
    final row = await _byKey(key).getSingleOrNull();
    if (row == null) {
      await _db
          .into(_db.assets)
          .insert(
            AssetsCompanion.insert(
              localId: key.localId,
              resource: key.resource,
              deviceId: key.deviceId,
              modifiedAt: modified,
              status: 'done',
              takenAt: Value(takenAt?.toUtc().millisecondsSinceEpoch),
              blake3: Value(blake3),
              size: Value(size),
              fileId: Value(fileId),
              fileName: Value(fileName),
              fileBlake3: Value(blake3),
              fileSize: Value(size),
            ),
          );
      return AdoptOutcome.adopted;
    }
    if (row.status != 'pending' ||
        row.fileId != null ||
        row.modifiedAt != modified) {
      return AdoptOutcome.kept;
    }
    await _update(
      key,
      _adopted(blake3: blake3, size: size, fileId: fileId, fileName: fileName),
    );
    return AdoptOutcome.adopted;
  });

  /// The same for a resource the pass has just read: the row is `hashing` with the fresh hash of
  /// [ifGeneration] (its modification, hash and size), still has no Files link, and becomes
  /// `done` linked to [fileId] named [fileName] with that hash and size as the evidence, in one
  /// transaction and with the same guards as [adoptContinuedFile]. A row of another generation,
  /// in another state, with a link of its own or absent is [AdoptOutcome.kept], untouched
  /// (it is not this caller's any more); a device that no longer has [folderId] is
  /// [AdoptOutcome.folderNotBound], nothing written.
  Future<AdoptOutcome> adoptHashedFile(
    AssetKey key, {
    required String folderId,
    required AssetGeneration ifGeneration,
    required String fileId,
    required String fileName,
  }) => _tx(() async {
    if (!await _folderIsBound(key.deviceId, folderId)) {
      return AdoptOutcome.folderNotBound;
    }
    final row = await _byKey(key).getSingleOrNull();
    if (row == null ||
        row.status != 'hashing' ||
        row.fileId != null ||
        row.generation != ifGeneration) {
      return AdoptOutcome.kept;
    }
    await _update(
      key,
      _adopted(
        blake3: ifGeneration.blake3,
        size: ifGeneration.size,
        fileId: fileId,
        fileName: fileName,
      ),
    );
    return AdoptOutcome.adopted;
  });

  /// Links a shared item the pass has just read to the file an earlier backup sent for it, and
  /// says whether there is one. Turning Shared Albums off and on again gives every item a new id
  /// on the phone; it is the same one when the bytes, the time it was taken and [name] are, where
  /// Files may have put a number behind the name. The row must still be [ifGeneration] with no
  /// link of its own.
  Future<bool> adoptSharedSentBefore(
    AssetKey key, {
    required AssetGeneration ifGeneration,
    required String name,
  }) => _tx(() async {
    final row = await _byKey(key).getSingleOrNull();
    final takenAt = row?.takenAt;
    if (row == null ||
        takenAt == null ||
        row.sharedAlbumIds == null ||
        row.status != 'hashing' ||
        row.fileId != null ||
        row.generation != ifGeneration) {
      return false;
    }
    final sent =
        await (_db.select(_db.assets)..where(
              (a) =>
                  _sharedAndDated(a, key.deviceId) &
                  a.localId.equals(key.localId).not() &
                  a.resource.equals(key.resource) &
                  a.status.equals('done') &
                  a.takenAt.equals(takenAt) &
                  a.fileId.isNotNull() &
                  a.fileBlake3.equals(ifGeneration.blake3) &
                  a.fileSize.equals(ifGeneration.size),
            ))
            .get();
    for (final before in sent) {
      final fileName = before.fileName;
      if (fileName == null || !_isNumbered(fileName, name)) continue;
      await _update(
        key,
        _adopted(
          blake3: ifGeneration.blake3,
          size: ifGeneration.size,
          fileId: before.fileId!,
          fileName: fileName,
        ),
      );
      return true;
    }
    return false;
  });

  // Whether [fileName] is [name], or [name] with the number Files puts behind a taken one.
  static bool _isNumbered(String fileName, String name) {
    final dot = name.lastIndexOf('.');
    final stem = dot > 0 ? name.substring(0, dot) : name;
    final end = dot > 0 ? name.substring(dot) : '';
    return fileName == name ||
        RegExp('^${RegExp.escape(stem)} \\(\\d+\\)${RegExp.escape(end)}\$')
            .hasMatch(fileName);
  }

  /// Whether the device has [folderId] as its folder; an unknown device is [LedgerUnknownDevice].
  Future<bool> _folderIsBound(String deviceId, String folderId) async {
    final device = await (_db.select(
      _db.devices,
    )..where((d) => d.id.equals(deviceId))).getSingleOrNull();
    if (device == null) throw const LedgerUnknownDevice();
    return device.rootFolderId == folderId;
  }

  // What an adopted row is: done, with the link and its content as the evidence, and nothing
  // left of an upload, an attempt or a problem.
  AssetsCompanion _adopted({
    required String blake3,
    required int size,
    required String fileId,
    required String fileName,
  }) => AssetsCompanion(
    status: const Value('done'),
    blake3: Value(blake3),
    size: Value(size),
    fileId: Value(fileId),
    fileName: Value(fileName),
    fileBlake3: Value(blake3),
    fileSize: Value(size),
    uploadUrl: const Value(null),
    idemKey: const Value(null),
    uploadBlake3: const Value(null),
    uploadSize: const Value(null),
    attempts: const Value(0),
    lastProblem: const Value(null),
    retryNotBefore: const Value(null),
  );

  /// `hashing` to `done` for a resource whose fresh hash equals the content its
  /// Files link already holds (a metadata-only change, or an unchanged resource
  /// of an edited asset): the link, its name and its content identity stay, the
  /// upload state, attempts and problem are cleared, and no upload or relink
  /// happens. Refused with [LedgerInvalidTransition], writing nothing, unless
  /// the row is `hashing` with a fresh hash, has a link, and blake3 and size
  /// both equal `file_blake3` and `file_size`.
  ///
  /// This is the call after `uploadPlanFor` answers `AlreadyBackedUp`; the
  /// engine order (pending: not built yet) is `recordHash`, `uploadPlanFor`,
  /// then this when equal, or `markUploading` before the uploader, `markLinking`,
  /// link under the edited name and `markDone` when different.
  Future<void> keepLinkedFile(AssetKey key) => _tx(() async {
    final row = await _require(key);
    final same =
        row.status == 'hashing' &&
        row.fileId != null &&
        row.blake3 != null &&
        row.blake3 == row.fileBlake3 &&
        row.size != null &&
        row.size == row.fileSize;
    if (!same) throw LedgerInvalidTransition(from: row.status, to: 'done');
    await _update(
      key,
      const AssetsCompanion(
        status: Value('done'),
        uploadUrl: Value(null),
        idemKey: Value(null),
        uploadBlake3: Value(null),
        uploadSize: Value(null),
        attempts: Value(0),
        lastProblem: Value(null),
      ),
    );
  });

  /// Gives up on a resource without failing it, keeping the reason code.
  ///
  /// With [ifGeneration] only for that generation of the row, else [LedgerRowReplaced].
  Future<void> markSkipped(
    AssetKey key, {
    required String problem,
    AssetGeneration? ifGeneration,
  }) async => _transition(
    key,
    'skipped',
    AssetsCompanion(lastProblem: Value(requireProblemCode(problem))),
    ifGeneration: ifGeneration,
  );

  /// Counts an item-level failure with its [problem] code. The resource goes
  /// back to `pending`; the third failure makes it `failed`, which only a
  /// manual retry leaves.
  ///
  /// With [ifGeneration] only for that generation of the row, else [LedgerRowReplaced].
  Future<void> recordFailure(
    AssetKey key, {
    required String problem,
    AssetGeneration? ifGeneration,
  }) async {
    final code = requireProblemCode(problem);
    return _tx(() async {
      final row = await _require(key);
      _requireGeneration(row, ifGeneration);
      if (!_inFlight.contains(row.status)) {
        throw LedgerInvalidTransition(from: row.status, to: 'failed');
      }
      final attempts = row.attempts + 1;
      await _update(
        key,
        AssetsCompanion(
          status: Value(attempts >= maxAttempts ? 'failed' : 'pending'),
          attempts: Value(attempts),
          lastProblem: Value(code),
          retryNotBefore: const Value(null),
        ),
      );
    });
  }

  /// Takes a `linking` row back to `uploading` because the server no longer holds the content
  /// it was to be linked from: the saved upload (URL, key, content identity) is dropped, the
  /// hash and size stay, and the attempt is counted under [problem]. The third attempt makes
  /// the row `failed` instead, which only a manual retry leaves. Returns the status the row
  /// has now, `uploading` or `failed`.
  ///
  /// Any other status is [LedgerInvalidTransition]; with [ifGeneration] only for that
  /// generation of the row, else [LedgerRowReplaced].
  Future<String> returnToUpload(
    AssetKey key, {
    required String problem,
    AssetGeneration? ifGeneration,
  }) async {
    final code = requireProblemCode(problem);
    return _tx(() async {
      final row = await _require(key);
      _requireGeneration(row, ifGeneration);
      if (row.status != 'linking') {
        throw LedgerInvalidTransition(from: row.status, to: 'uploading');
      }
      final attempts = row.attempts + 1;
      final status = attempts >= maxAttempts ? 'failed' : 'uploading';
      await _update(
        key,
        AssetsCompanion(
          status: Value(status),
          attempts: Value(attempts),
          lastProblem: Value(code),
          uploadUrl: const Value(null),
          idemKey: const Value(null),
          uploadBlake3: const Value(null),
          uploadSize: const Value(null),
          retryNotBefore: const Value(null),
        ),
      );
      return status;
    });
  }

  /// Saves the resumable upload of [key]: its idempotency key and, once the
  /// server created the upload, its URL, together with the content they belong
  /// to.
  ///
  /// The engine marks a resource `uploading` before it calls the uploader, so
  /// the row must be `uploading`, and [blake3] and [size] must equal its fresh
  /// hash; with [ifGeneration] it must also still be that generation ([LedgerRowReplaced]
  /// otherwise), so a save made for replaced content, even identical bytes, is refused. Any other status, no fresh hash or a different one throws
  /// [LedgerUploadStateMismatch] and writes nothing: a late save never outlives
  /// the content or the step it was made for. [clearUploadState] is allowed in
  /// any status, and reading the state is status-agnostic (the content identity
  /// gates it; `done` already clears it).
  Future<void> saveUploadState(
    AssetKey key, {
    required String blake3,
    required int size,
    required String idemKey,
    String? uploadUrl,
    AssetGeneration? ifGeneration,
  }) => _tx(() async {
    final row = await _require(key);
    _requireGeneration(row, ifGeneration);
    if (row.status != 'uploading' || row.blake3 != blake3 || row.size != size) {
      throw const LedgerUploadStateMismatch();
    }
    await _update(
      key,
      AssetsCompanion(
        idemKey: Value(idemKey),
        uploadUrl: Value(uploadUrl),
        uploadBlake3: Value(blake3),
        uploadSize: Value(size),
      ),
    );
  });

  /// Forgets the stored upload of [key] (URL, key and content identity);
  /// nothing else changes, and an unknown asset is a no-op. With [ifGeneration], a row
  /// that is no longer that generation keeps what it has: the state is not the caller's.
  Future<void> clearUploadState(
    AssetKey key, {
    AssetGeneration? ifGeneration,
  }) => _tx(() async {
    await _requireDevice(key.deviceId);
    if (ifGeneration != null) {
      final row = await _byKey(key).getSingleOrNull();
      if (row == null || row.generation != ifGeneration) return;
    }
    await _update(
      key,
      const AssetsCompanion(
        uploadUrl: Value(null),
        idemKey: Value(null),
        uploadBlake3: Value(null),
        uploadSize: Value(null),
      ),
    );
  });

  /// Records that the server asked not to be sent [key] before [until] (`Retry-After`, or the
  /// backoff), so a run that starts later, after a restart, waits too.
  ///
  /// Only for the row the caller worked on: [ifGeneration] must still be its generation and it
  /// must still be `uploading` or `linking`; otherwise nothing is written and the answer is
  /// `false` (the row was replaced or finished meanwhile, and a wait never moves to a new
  /// generation). Any later change of the row's state clears the time.
  Future<bool> deferItem(
    AssetKey key,
    DateTime until, {
    required AssetGeneration ifGeneration,
  }) => _tx(() async {
    final row = await _require(key);
    if (row.generation != ifGeneration || !_waiting.contains(row.status)) {
      return false;
    }
    await _update(
      key,
      AssetsCompanion(
        retryNotBefore: Value(until.toUtc().millisecondsSinceEpoch),
      ),
    );
    return true;
  });

  /// The pause for a full store that [deviceId] holds, or null.
  Future<StoragePause?> storagePause(String deviceId) => _read(() async {
    final device = await (_db.select(
      _db.devices,
    )..where((d) => d.id.equals(deviceId))).getSingleOrNull();
    if (device == null) throw const LedgerUnknownDevice();
    final at = device.storageRecheckAt;
    if (at == null) return null;
    final name = device.storageScope;
    return StoragePause(
      StorageScope.values.firstWhere(
        (v) => v.name == name,
        orElse: () => StorageScope.unknown,
      ),
      DateTime.fromMillisecondsSinceEpoch(at, isUtc: true),
    );
  });

  /// Records that the server said the storage of [scope] is full: scheduled runs do not try
  /// again before [recheckAt]. Replaces an earlier pause, but never with an earlier time: an
  /// answer that asks for less than a pause already holds leaves it as it is.
  Future<void> pauseForStorage(
    String deviceId,
    StorageScope scope, {
    required DateTime recheckAt,
  }) => _tx(() async {
    final device = await (_db.select(
      _db.devices,
    )..where((d) => d.id.equals(deviceId))).getSingleOrNull();
    if (device == null) throw const LedgerUnknownDevice();
    final held = device.storageRecheckAt;
    if (held != null && held > recheckAt.toUtc().millisecondsSinceEpoch) return;
    await (_db.update(_db.devices)..where((d) => d.id.equals(deviceId))).write(
      DevicesCompanion(
        storageScope: Value(scope.name),
        storageRecheckAt: Value(recheckAt.toUtc().millisecondsSinceEpoch),
      ),
    );
  });

  /// Ends the pause for a full store, if there is one.
  Future<void> clearStoragePause(String deviceId) => _tx(() async {
    await _requireDevice(deviceId);
    await (_db.update(_db.devices)..where((d) => d.id.equals(deviceId))).write(
      const DevicesCompanion(
        storageScope: Value(null),
        storageRecheckAt: Value(null),
      ),
    );
  });

  /// The rows of [deviceId] that the uploader holds (`uploading` or `linking`), newest first: by
  /// when the media was taken, else by its last modification, then by id so the order is
  /// the same every time. What a run takes next, so the photo just taken goes before the
  /// backlog of years.
  Future<List<AssetRow>> uploadQueue(String deviceId) => _read(() {
    final query = _db.select(_db.assets)
      ..where(
        (a) =>
            a.deviceId.equals(deviceId) &
            a.status.isIn(const ['uploading', 'linking']),
      )
      ..orderBy([
        (a) => OrderingTerm.desc(coalesce([a.takenAt, a.modifiedAt])),
        (a) => OrderingTerm.asc(a.localId),
        (a) => OrderingTerm.asc(a.resource),
      ]);
    return query.get();
  });

  /// The resources of [deviceId] that are not settled: `pending`, in flight (`hashing`,
  /// `uploading`, `linking`) or `failed`. `done` and `skipped` (what the server will never take)
  /// are settled. A read only.
  Future<List<AssetRow>> unfinishedRows(String deviceId) => _read(
    () =>
        (_db.select(_db.assets)..where(
              (a) =>
                  a.deviceId.equals(deviceId) &
                  a.status.isIn(const [
                    'pending',
                    'hashing',
                    'uploading',
                    'linking',
                    'failed',
                  ]),
            ))
            .get(),
  );

  /// Deletes the unsettled rows of [deviceId] whose asset [keep] does not want, and returns them.
  /// A row with a Files link stays: it is the evidence of an earlier backup.
  Future<List<AssetRow>> dropUnfinished(
    String deviceId, {
    required bool Function(String localId) keep,
  }) => _tx(() async {
    final rows =
        await (_db.select(_db.assets)..where(
              (a) =>
                  a.deviceId.equals(deviceId) &
                  a.status.isNotIn(const ['done']) &
                  a.fileId.isNull(),
            ))
            .get();
    final dropped = [
      for (final row in rows)
        if (!keep(row.localId)) row,
    ];
    for (final row in dropped) {
      await (_db.delete(_db.assets)..where(
            (a) =>
                a.deviceId.equals(deviceId) &
                a.localId.equals(row.localId) &
                a.resource.equals(row.resource),
          ))
          .go();
    }
    return dropped;
  });

  /// Deletes the unsettled rows of [deviceId] that came from shared albums of which none is in
  /// [ticked], and returns them. Nothing is listed: the row says where it is from, so an album
  /// the phone no longer shows is left out all the same. A row with a Files link stays.
  Future<List<AssetRow>> dropUnticked(
    String deviceId, {
    required Set<String>? ticked,
  }) => _tx(() async {
    final rows =
        await (_db.select(_db.assets)..where(
              (a) =>
                  a.deviceId.equals(deviceId) &
                  a.status.isNotIn(const ['done']) &
                  a.fileId.isNull() &
                  a.sharedAlbumIds.isNotNull(),
            ))
            .get();
    final dropped = [
      for (final row in rows)
        if (fromUntickedAlbum(row, ticked)) row,
    ];
    for (final row in dropped) {
      await (_db.delete(_db.assets)..where(
            (a) =>
                a.deviceId.equals(deviceId) &
                a.localId.equals(row.localId) &
                a.resource.equals(row.resource),
          ))
          .go();
    }
    return dropped;
  });

  /// Opens a run and returns its id.
  ///
  /// A run belongs to the ledger, so to one account, not to a device: each
  /// install registers one device, which makes this "one engine run per device"
  /// (design D6). A second device on one ledger would need the run table to
  /// name its device.
  Future<int> startRun({required String trigger, required DateTime at}) async {
    final row = RunsCompanion.insert(
      startedAt: Value(at.toUtc().millisecondsSinceEpoch),
      trigger: Value(requireProblemCode(trigger)),
    );
    return _guard(() => _db.into(_db.runs).insert(row));
  }

  /// Closes the open run [id] with its counts and, if it stopped early, why.
  Future<void> endRun(
    int id, {
    required DateTime at,
    required int uploaded,
    required int skipped,
    required int failed,
    required int bytes,
    String? stopReason,
  }) async {
    final values = RunsCompanion(
      endedAt: Value(at.toUtc().millisecondsSinceEpoch),
      uploaded: Value(uploaded),
      skipped: Value(skipped),
      failed: Value(failed),
      bytes: Value(bytes),
      stopReason: Value(
        stopReason == null ? null : requireProblemCode(stopReason),
      ),
    );
    final changed = await _guard(
      () => (_db.update(
        _db.runs,
      )..where((r) => r.id.equals(id) & r.endedAt.isNull())).write(values),
    );
    if (changed == 0) throw StateError('run $id is not open');
  }

  /// The run [id], or null.
  Future<RunRow?> run(int id) => _read(
    () =>
        (_db.select(_db.runs)..where((r) => r.id.equals(id))).getSingleOrNull(),
  );

  /// Item-level failures after which a resource is `failed`.
  static const int maxAttempts = 3;

  static const Set<String> _inFlight = {'hashing', 'uploading', 'linking'};

  static const Set<String> _waiting = {'uploading', 'linking'};

  static const Map<String, Set<String>> _allowed = {
    'pending': {'hashing', 'skipped'},
    'hashing': {'uploading', 'linking', 'skipped', 'pending'},
    'uploading': {'linking', 'pending', 'skipped'},
    'linking': {'done', 'pending'},
  };

  SimpleSelectStatement<$AssetsTable, AssetRow> _byKey(AssetKey key) =>
      _db.select(_db.assets)..where(
        (a) =>
            a.deviceId.equals(key.deviceId) &
            a.localId.equals(key.localId) &
            a.resource.equals(key.resource),
      );

  // Every asset write starts here, inside its transaction, so a row never
  // names a device this ledger does not hold (the schema has no foreign key).
  Future<T> _tx<T>(Future<T> Function() body) =>
      _guard(() => _db.transaction(body));

  // No driver exception leaves the ledger (see _mapDriverErrors). Every write is one statement
  // or one transaction, which drift rolls back when it fails, so it can be tried again.
  Future<T> _guard<T>(Future<T> Function() write) => _mapDriverErrors(
    () => whenLedgerUnlocked(write),
    (type) => LedgerWriteFailed(causeType: type),
  );

  Future<T> _read<T>(Future<T> Function() read) => _mapDriverErrors(
    () => whenLedgerUnlocked(read),
    (type) => LedgerReadFailed(causeType: type),
  );

  Future<AssetRow> _require(AssetKey key) async {
    await _requireDevice(key.deviceId);
    return await _byKey(key).getSingleOrNull() ??
        (throw const LedgerUnknownAsset());
  }

  Future<void> _requireDevice(String deviceId) async {
    final device = await (_db.select(
      _db.devices,
    )..where((d) => d.id.equals(deviceId))).getSingleOrNull();
    if (device == null) throw const LedgerUnknownDevice();
  }

  Future<void> _update(AssetKey key, AssetsCompanion values) =>
      (_db.update(_db.assets)..where(
            (a) =>
                a.deviceId.equals(key.deviceId) &
                a.localId.equals(key.localId) &
                a.resource.equals(key.resource),
          ))
          .write(values);

  void _requireGeneration(AssetRow row, AssetGeneration? expected) {
    if (expected != null && row.generation != expected) {
      throw const LedgerRowReplaced();
    }
  }

  Future<void> _transition(
    AssetKey key,
    String to,
    AssetsCompanion values, {
    AssetGeneration? ifGeneration,
    String? ifFolder,
  }) => _tx(() async {
    final row = await _require(key);
    _requireGeneration(row, ifGeneration);
    final needsHash = to == 'uploading' || to == 'linking';
    if (!(_allowed[row.status]?.contains(to) ?? false) ||
        (needsHash && (row.blake3 == null || row.size == null))) {
      throw LedgerInvalidTransition(from: row.status, to: to);
    }
    if (ifFolder != null && !await _folderIsBound(key.deviceId, ifFolder)) {
      throw const LedgerFolderChanged();
    }
    // Done records which content the Files link holds.
    final linked = to == 'done'
        ? values.copyWith(
            fileBlake3: Value(row.blake3),
            fileSize: Value(row.size),
          )
        : values;
    // Any change of state ends a wait the server asked for: it was for the state before.
    await _update(
      key,
      linked.copyWith(status: Value(to), retryNotBefore: const Value(null)),
    );
  });

  /// Closes the database.
  Future<void> close() => _db.close();
}

/// How long a read or write waits for another connection's lock before it fails.
const ledgerLockPatience = Duration(seconds: 5);

/// Runs [body], and again while another connection holds the ledger's lock, for at most
/// [ledgerLockPatience]. The pause between tries lets a connection of this isolate finish, which
/// SQLite's own busy wait, on the calling thread, never does. [body] is one statement or one
/// transaction, so that a try that met the lock left nothing behind.
Future<T> whenLedgerUnlocked<T>(Future<T> Function() body) async {
  final clock = Stopwatch()..start();
  var pause = const Duration(milliseconds: 10);
  while (true) {
    try {
      return await body();
    } on SqliteException catch (e) {
      // SQLITE_BUSY and SQLITE_LOCKED, whatever the extended code.
      final code = e.extendedResultCode & 0xff;
      if ((code != 5 && code != 6) ||
          clock.elapsed + pause > ledgerLockPatience) {
        rethrow;
      }
      await Future<void>.delayed(pause);
      pause = pause * 2 > const Duration(milliseconds: 200)
          ? const Duration(milliseconds: 200)
          : pause * 2;
    }
  }
}

// Whatever the driver throws (SqliteException, DriftWrappedException,
// DriftRemoteException from an isolate executor, a closed database) can carry a
// statement and its values, so only a fixed code and the cause's type leave;
// the stack trace stays.
Future<T> _mapDriverErrors<T>(
  Future<T> Function() body,
  LedgerException Function(String causeType) failure,
) async {
  try {
    return await body();
  } on LedgerException {
    rethrow;
  } on Object catch (cause, stack) {
    Error.throwWithStackTrace(failure(cause.runtimeType.toString()), stack);
  }
}
