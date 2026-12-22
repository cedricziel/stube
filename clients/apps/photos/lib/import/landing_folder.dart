import 'import_queue.dart';
import 'remote_access.dart';

/// Creating a folder answered 409 `urn:stube:problem:files:name-conflict`: the
/// name belongs to something else, which the caller must not read or use.
final class FolderNameTaken implements Exception {
  /// A refusal carries no detail: a code is all a caller needs.
  const FolderNameTaken();

  @override
  String toString() => 'FolderNameTaken';
}

/// The body of `POST /api/files/v1/folders`.
///
/// It has no `ensure`: that flag makes the call return whatever live folder
/// already has the name, which may be one the person shared on purpose (design
/// D5). There is deliberately no way to ask for it here.
final class NewFolderRequest {
  /// A request for a folder named [name] directly under [parent].
  const NewFolderRequest({required this.parent, required this.name});

  /// The id of the folder to create it in.
  final String parent;

  /// The new folder's name.
  final String name;

  /// The wire body.
  Map<String, Object?> toJson() => {'parent': parent, 'name': name};
}

/// What a read of a live folder says.
final class LandingFolderInfo {
  /// A live folder called [name].
  const LandingFolderInfo({required this.name});

  /// Its name.
  final String name;
}

/// The Files reads and the one write the landing folder needs.
abstract interface class LandingFiles {
  /// The id of the home space's root (`GET /spaces`, the item of kind `home`).
  Future<String> homeRoot();

  /// Creates a folder and returns its id. Throws [FolderNameTaken] on a 409
  /// name conflict.
  Future<String> createFolder(NewFolderRequest request);

  /// The live folder [id] (`GET /nodes/{id}`), or null when it is missing,
  /// trashed or not a folder (404).
  Future<LandingFolderInfo?> folder(String id);

  /// The ids from the home root down to [id] (`GET /nodes/{id}/path`), both
  /// included. A chain that does not start at the root is cut.
  Future<List<String>> chain(String id);

  /// How many shares exist on folder [folderId] (`GET /shares?object=...`).
  Future<int> shareCount(String folderId);

  /// How many share links exist on folder [folderId] (`GET /share-links?...`).
  Future<int> linkCount(String folderId);
}

/// What [LandingFolders] decided.
final class LandingOutcome {
  const LandingOutcome._({
    required this.folderId,
    required this.reason,
    required this.importAnywayOffered,
  });

  const LandingOutcome._ready(String folderId)
    : this._(folderId: folderId, reason: null, importAnywayOffered: false);

  const LandingOutcome._held(String reason, {bool importAnywayOffered = false})
    : this._(
        folderId: null,
        reason: reason,
        importAnywayOffered: importAnywayOffered,
      );

  /// A check that was not applied: the batch is held for a reason of its own,
  /// or the folder it checked is no longer the recorded one.
  const LandingOutcome._notApplied(String reason)
    : this._(folderId: null, reason: reason, importAnywayOffered: false);

  /// The checked folder, when the batch may import into it.
  final String? folderId;

  /// The named cause when the batch may not import: `folder_shared`,
  /// `folder_unknown` or `access` from this check; the batch's own hold reason
  /// when something else holds it (the check then reads nothing and writes
  /// nothing); a send block of the queue (`offline`, `waiting_for_wifi`,
  /// `roaming`, `account_mismatch`, `household_mismatch`), when no request may
  /// be made now; `superseded` when the folder checked was replaced meanwhile.
  final String? reason;

  /// Whether the person may acknowledge the folder's audience and import
  /// anyway. Only a found share or link can be acknowledged; a missing,
  /// unreadable or cut folder never can.
  final bool importAnywayOffered;

  /// Whether the batch may create files in [folderId].
  bool get isReady => folderId != null;

  /// Whether the check found something but wrote nothing, because the folder
  /// or the item it was run for was replaced meanwhile.
  bool get isSuperseded => reason == 'superseded';
}

/// The private folder an account imports into (design D5).
///
/// The app creates a fresh folder and records it. It never reuses a folder by
/// name, never reads one it did not create, and checks at the start of every
/// run that the folder is live and that neither it nor any ancestor up to the
/// home root carries a share or a link. The check holds for the moment it ran:
/// it is repeated by the next run and promises nothing about the one in progress.
final class LandingFolders {
  /// Resolves landing folders of [queue]'s account through [files].
  LandingFolders({
    required this.queue,
    required this.files,
    DateTime Function()? now,
  }) : _now = now ?? DateTime.now;

  /// The queue that records the folder.
  final ImportQueue queue;

  /// The Files server.
  final LandingFiles files;

  final DateTime Function() _now;

  static const _baseName = 'Shared to Stube';
  static const _nameAttempts = 50;

  /// Makes the landing folder of [batchId] ready, or holds the batch.
  ///
  /// Uses the recorded folder only after it was read and its whole chain was
  /// checked now; a deleted one is replaced by a fresh folder, which is checked
  /// like any other.
  Future<LandingOutcome> prepare(String batchId, {ItemGuard? onlyFor}) async {
    final batch =
        await queue.batch(batchId) ?? (throw const ImportUnknownBatch());
    return _guarded(batch, onlyFor: onlyFor, (checked, gate) async {
      await gate.pass();
      final root = await files.homeRoot();
      final recorded = checked.folderId;
      if (recorded != null) {
        await gate.pass();
        final info = await files.folder(recorded);
        if (info != null) {
          return _check(batch, recorded, root, gate);
        }
      }
      return _createAndCheck(batch, root, checked, gate);
    });
  }

  /// The person chose a new private folder: creates the next free name, records
  /// it and checks it like any other.
  Future<LandingOutcome> chooseNewFolder(String batchId) async {
    final batch =
        await queue.batch(batchId) ?? (throw const ImportUnknownBatch());
    return _guarded(batch, (checked, gate) async {
      await gate.pass();
      return _createAndCheck(batch, await files.homeRoot(), checked, gate);
    });
  }

  Future<LandingOutcome> _guarded(
    ImportBatchRow batch,
    Future<LandingOutcome> Function(_Checked checked, _Gate gate) body, {
    ItemGuard? onlyFor,
  }) async {
    // A hold for another reason is neither read past nor replaced: no Files
    // call is made while it stands.
    final own = await _otherHold(batch.id);
    if (own != null) return own;
    // No request while the network or the session does not allow this batch
    // one (design D10, D11): nothing is read and nothing is written, and the
    // next run asks again. The gate is asked again before every request below
    // and before the result is written, so an account or network that changed
    // while an answer was awaited never makes a follow-up request or a hold.
    final gate = _Gate(queue, batch.id);
    final block = await gate.reason();
    if (block != null) return LandingOutcome._notApplied(block);
    // The folder this check is about, as recorded when it began. It changes
    // only when this very run records a new one. A result for any other folder
    // than the one recorded when it is written is superseded, failure or not.
    final checked = _Checked(
      (await queue.landingFolder(batch.householdId))?.folderId,
    );
    LandingOutcome outcome;
    try {
      outcome = await body(checked, gate);
    } on SendDenied catch (denied) {
      return LandingOutcome._notApplied(denied.reason);
    } on RemoteAccessDenied {
      outcome = const LandingOutcome._held('access');
    } on RemoteFailure catch (failure) {
      // A refusal for pace says nothing of the folder: the caller waits and asks again.
      if (failure.kind == RemoteFailureKind.rateLimited) rethrow;
      outcome = const LandingOutcome._held('folder_unknown');
    }
    final late = await gate.reason();
    if (late != null) return LandingOutcome._notApplied(late);
    // The queue rechecks both conditions inside the write, because either may
    // have changed while the check was reading.
    final applied = outcome.isReady
        ? await queue.useLandingFolder(
            batch.id,
            folderId: outcome.folderId!,
            verifiedAt: _now(),
          )
        : await queue.holdForLandingFolder(
            batch.id,
            checkedFolder: checked.folderId,
            reason: outcome.reason!,
            now: _now(),
            onlyFor: onlyFor,
          );
    if (applied) return outcome;
    return await _otherHold(batch.id) ??
        const LandingOutcome._notApplied('superseded');
  }

  Future<LandingOutcome?> _otherHold(String batchId) async {
    final current =
        await queue.batch(batchId) ?? (throw const ImportUnknownBatch());
    if (current.state == 'cancelled') {
      return const LandingOutcome._notApplied('cancelled');
    }
    if (current.state != 'held' ||
        ImportQueue.landingFolderHolds.contains(current.reason)) {
      return null;
    }
    return LandingOutcome._notApplied(current.reason ?? 'held');
  }

  Future<LandingOutcome> _createAndCheck(
    ImportBatchRow batch,
    String root,
    _Checked checked,
    _Gate gate,
  ) async {
    for (var n = 1; n <= _nameAttempts; n++) {
      final name = n == 1 ? _baseName : '$_baseName ($n)';
      final String id;
      try {
        await gate.pass();
        id = await files.createFolder(
          NewFolderRequest(parent: root, name: name),
        );
      } on FolderNameTaken {
        continue;
      }
      // Written only if nothing changed while the create was in flight: the
      // batch, the session and the network are read again, and the folder
      // recorded must still be the one this run began with. A refusal records
      // nothing, holds nothing and makes no further request; the folder just
      // created is left unused.
      final refused = await queue.recordCreatedLandingFolder(
        batch.id,
        expectedPrior: checked.folderId,
        folderId: id,
        name: name,
        now: _now(),
      );
      if (refused != null) return LandingOutcome._notApplied(refused);
      checked.folderId = id;
      return _check(batch, id, root, gate);
    }
    return const LandingOutcome._held('folder_unknown');
  }

  // Every node from the home root to [id] must answer both share routes with
  // nothing. Anything that cannot be answered counts as unknown, ahead of a
  // found share: a share can be acknowledged, an unknown cannot.
  Future<LandingOutcome> _check(
    ImportBatchRow batch,
    String id,
    String root,
    _Gate gate,
  ) async {
    await gate.pass();
    final chain = await files.chain(id);
    if (chain.isEmpty || chain.first != root || chain.last != id) {
      return const LandingOutcome._held('folder_unknown');
    }
    var shared = false;
    String? unreadable;
    for (final node in chain) {
      for (final count in [files.shareCount, files.linkCount]) {
        await gate.pass();
        try {
          if (await count(node) > 0) shared = true;
        } on RemoteAccessDenied {
          unreadable = 'access';
        } on RemoteFailure catch (failure) {
          if (failure.kind == RemoteFailureKind.rateLimited) rethrow;
          unreadable ??= 'folder_unknown';
        }
      }
    }
    if (unreadable != null) return LandingOutcome._held(unreadable);
    if (shared) {
      return const LandingOutcome._held(
        'folder_shared',
        importAnywayOffered: true,
      );
    }
    return LandingOutcome._ready(id);
  }
}

// The landing folder a check is about: the one recorded when it began, then the
// one it records itself.
final class _Checked {
  _Checked(this.folderId);

  String? folderId;
}

// The gate of one folder check: asked before every request it makes.
final class _Gate {
  _Gate(this._queue, this._batchId);

  final ImportQueue _queue;
  final String _batchId;

  Future<String?> reason() => _queue.sendBlockFor(_batchId);

  /// Returns when the request may go; throws [SendDenied] when it may not.
  Future<void> pass() async {
    final reason = await this.reason();
    if (reason != null) throw SendDenied(reason);
  }
}
