import 'dart:io';

import 'import_queue.dart';
import 'staging_area.dart';

/// The queue offered for adoption belongs to another server or account than
/// the staging area the batch was staged in.
final class StagingScopeMismatch extends StagingException {
  /// The refusal carries no scope: a code is all a caller needs.
  const StagingScopeMismatch();

  @override
  String toString() => 'StagingScopeMismatch';
}

/// The queue offered for adoption works under another generation (epoch) of
/// the account than the staging area the batch was staged in: the batch is
/// from before the account last signed out, or the queue from before it.
final class StagingGenerationMismatch extends StagingException {
  /// The refusal carries no epoch: a code is all a caller needs.
  const StagingGenerationMismatch();

  @override
  String toString() => 'StagingGenerationMismatch';
}

/// A confirmed batch that has no batch row yet.
final class PendingAdoption {
  /// A batch waiting to be adopted.
  const PendingAdoption({
    required this.batchId,
    required this.itemCount,
    required this.confirmedAt,
  });

  /// The batch's id.
  final String batchId;

  /// How many items it holds.
  final int itemCount;

  /// When it was confirmed.
  final DateTime? confirmedAt;
}

/// What a sweep did.
final class SweepReport {
  /// The outcome of one sweep.
  const SweepReport({
    required this.deleted,
    required this.pendingAdoption,
    required this.unreadable,
    this.failed = const [],
    this.freedBytes = 0,
  });

  /// Batches whose directories were deleted.
  final List<String> deleted;

  /// Confirmed batches kept because the app has not adopted them.
  final List<String> pendingAdoption;

  /// Directories left alone because their manifest could not be read or does
  /// not describe them.
  final List<String> unreadable;

  /// Batches that should have been deleted and could not be; the next sweep finds them again.
  final List<String> failed;

  /// The bytes of the files the sweep deleted.
  final int freedBytes;
}

/// Adoption of confirmed batches and the expiry sweep (design D12).
extension StagingAdoption on StagingArea {
  // Directory names of this account, links excluded (a link is never entered).
  List<String> _batchIds() {
    if (!directoriesAreSafe || !accountDirectory.existsSync()) {
      return const [];
    }
    return [
      for (final entity in accountDirectory.listSync(followLinks: false))
        if (entity is Directory)
          entity.uri.pathSegments.where((s) => s.isNotEmpty).last,
    ]..sort();
  }

  Future<StagingBatch?> _read(String id) async {
    try {
      return await batch(id);
    } on Object {
      return null;
    }
  }

  /// The confirmed batches the app has not adopted yet, by id.
  Future<List<PendingAdoption>> pendingAdoption() async => [
    for (final id in _batchIds())
      if ((await _read(id)) case final b?
          when b.manifest.phase == StagingPhase.confirmed)
        PendingAdoption(
          batchId: id,
          itemCount: b.manifest.items.length,
          confirmedAt: b.manifest.confirmedAt,
        ),
  ];

  /// Adopts the confirmed batch [batchId] into [queue]: the batch row and its
  /// items in one transaction, then the manifest flips to `adopted`.
  ///
  /// The queue must belong to this area's own server and account; that is
  /// checked first, before anything is read or written, and a queue of another
  /// scope throws [StagingScopeMismatch]. A manifest that does not describe its
  /// directory throws [StagingManifestInvalid] and stays as it is, and so does a
  /// batch with a staged item that is not a plain file ([StagingUnsafePath]).
  /// Idempotent by
  /// batch id: a row that already exists (a crash between the write and the
  /// flip) is not written again. Returns whether it wrote the row.
  Future<bool> adopt(String batchId, ImportQueue queue) async {
    if (queue.scope != scope) throw const StagingScopeMismatch();
    // Staged under this area's epoch and adopted by a handle of the same one;
    // the transaction below reads the scope row again (and so refuses a handle
    // whose epoch is no longer the row's).
    if (queue.epoch != epoch) throw const StagingGenerationMismatch();
    final staged = await batch(batchId);
    if (staged == null) throw StateError('no such staged batch');
    final manifest = staged.manifest;
    final choices = manifest.choices;
    if (manifest.phase == StagingPhase.adopted) return false;
    if (manifest.phase != StagingPhase.confirmed) {
      throw StateError('only a confirmed batch can be adopted');
    }
    // A staged file that is a link (or anything but a plain file) would make
    // the upload read whatever it points at: refused, and the batch is kept for
    // the person to discard.
    for (final i in manifest.items) {
      final type = FileSystemEntity.typeSync(
        '${staged.directory.path}/${i.id}',
        followLinks: false,
      );
      if (type != FileSystemEntityType.file) throw const StagingUnsafePath();
    }
    await atStep('adopt');
    final created = await queue.atomically(epoch: epoch, () async {
      if (await queue.batch(batchId) != null) return false;
      await queue.createBatch(
        id: batchId,
        owner: scope,
        householdId: manifest.householdId!,
        createdAt: manifest.createdAt,
        confirmedAt: manifest.confirmedAt,
        albumId: choices?.albumId,
        albumRole: choices?.albumRole,
        cellularOk: choices?.cellular ?? false,
      );
      // The person's acknowledgement as they gave it, with their time.
      final ack = choices?.ack;
      if (ack != null) {
        await queue.acknowledgeAudience(
          batchId,
          albumId: ack.albumId,
          role: ack.role,
          shared: ack.shared,
          now: ack.at,
        );
      }
      for (final i in manifest.items) {
        // Items are numbered per share (`s0`, `s1`): the row id carries the
        // batch, so a second share's first file is not the first one's.
        await queue.addItem(
          id: '$batchId:${i.id}',
          batchId: batchId,
          groupId: i.groupId,
          part: i.part,
          stagedName: i.id,
          displayName: i.displayName,
          mediaType: i.mediaType,
          size: i.size,
        );
      }
      return true;
    });
    await staged.markAdopted();
    return created;
  }

  /// Deletes the staging of [batchId] (the person discarded it).
  Future<void> discard(String batchId) => deleteBatch(batchId);

  /// Deletes what has expired, inside this account only (design D12):
  ///
  /// - a `staging` or `unconfirmed` batch whose lease is older than the TTL;
  /// - temporary files older than the TTL where no fresh lease is held.
  ///
  /// It keeps every confirmed batch (reporting it as waiting for adoption),
  /// every directory with a fresh lease, every batch whose manifest does not
  /// describe it (reported as unreadable), and every batch in
  /// [batchIdsWithRows]: the batches the queue holds a row for, which the
  /// engine owns. It never follows a link.
  ///
  /// A lease counts as fresh for [bounds]'s TTL. A caller that is the only copier of this account
  /// (the start of the import, which holds the account's owner) passes [abandonedAfter]: a copy
  /// renews its lease at least once a minute, so a lease that was not renewed for that long is no
  /// copy, and its files, which count against the cap, go at once and not after the TTL.
  Future<SweepReport> sweep({
    Set<String> batchIdsWithRows = const {},
    Duration? abandonedAfter,
  }) async {
    final deleted = <String>[],
        pending = <String>[],
        unreadable = <String>[],
        failed = <String>[];
    var freed = 0;
    for (final id in _batchIds()) {
      final StagingBatch staged;
      try {
        final read = await batch(id);
        if (read == null) continue;
        staged = read;
      } on Object {
        unreadable.add(id);
        continue;
      }
      final phase = staged.manifest.phase;
      final leased =
          phase == StagingPhase.staging || phase == StagingPhase.unconfirmed;
      final owned = batchIdsWithRows.contains(id);
      if (phase == StagingPhase.confirmed && !owned) pending.add(id);
      if (leased && !owned && _expired(staged, id, abandonedAfter)) {
        try {
          // Alone on the batch, and read again inside: a confirm or a discard that ran since the
          // look above has decided it, and a lease that was renewed makes it a copy again.
          final bytes = await exclusive(id, () async {
            final again = await batch(id);
            if (again == null) return null;
            final p = again.manifest.phase;
            final still =
                p == StagingPhase.staging || p == StagingPhase.unconfirmed;
            if (!still || !_expired(again, id, abandonedAfter)) return null;
            final size = _bytesOf(again.directory);
            await deleteBatch(id);
            return size;
          });
          if (bytes != null) {
            deleted.add(id);
            freed += bytes;
          }
        } on Object {
          failed.add(id);
        }
      } else if (!_fresh(staged, id, abandonedAfter)) {
        _sweepTemporaryFiles(staged.directory);
      }
    }
    return SweepReport(
      deleted: deleted,
      pendingAdoption: pending,
      unreadable: unreadable,
      failed: failed,
      freedBytes: freed,
    );
  }

  /// Deletes what dead copies left, to make room before a share is refused for the cap: the sweep
  /// with the short grace ([StagingBounds.abandonedAfter]), which never takes a batch this isolate
  /// made. A copy of another engine renews its lease at least once a minute and one that just
  /// began has just written it, so a copy that is running is never taken. Returns the bytes freed.
  Future<int> reclaimAbandoned() async {
    try {
      return (await sweep(abandonedAfter: bounds.abandonedAfter)).freedBytes;
    } on Object {
      return 0;
    }
  }

  // Whether the batch's lease still protects it. A lease clearly in the future (a clock that was
  // set ahead and back) protects nothing when a short grace is given.
  bool _fresh(StagingBatch staged, String id, Duration? abandonedAfter) {
    final leased =
        staged.manifest.phase == StagingPhase.staging ||
        staged.manifest.phase == StagingPhase.unconfirmed;
    if (!leased) return false;
    final age = now().difference(staged.leaseTime);
    if (abandonedAfter == null) return age <= bounds.ttl;
    if (madeHere(id)) return true;
    return age <= abandonedAfter && age >= -abandonedAfter;
  }

  bool _expired(StagingBatch staged, String id, Duration? abandonedAfter) =>
      !_fresh(staged, id, abandonedAfter);

  int _bytesOf(Directory directory) {
    var total = 0;
    for (final entity in directory.listSync(
      recursive: true,
      followLinks: false,
    )) {
      if (entity is! File) continue;
      final name = entity.uri.pathSegments.last;
      if (name == 'manifest.json' || name == 'lease') continue;
      total += entity.lengthSync();
    }
    return total;
  }

  void _sweepTemporaryFiles(Directory directory) {
    for (final entity in directory.listSync(followLinks: false)) {
      if (entity is! File || !entity.path.endsWith('.tmp')) continue;
      if (now().difference(entity.lastModifiedSync()) > bounds.ttl) {
        entity.deleteSync();
      }
    }
  }
}
