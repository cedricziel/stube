import 'dart:convert';

import 'package:crypto/crypto.dart' show sha256;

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

  /// Every share and share link on folder [folderId] itself, each as one line that changes when
  /// who it is for, what it allows or when it ends changes: the whole of what "Import anyway"
  /// acknowledges. Read only for a folder the counts found shared.
  Future<List<String>> audience(String folderId);
}

/// What [LandingFolders] decided.
final class LandingOutcome {
  const LandingOutcome._({
    required this.folderId,
    required this.reason,
    required this.importAnywayOffered,
    this.seen,
    this.acknowledge,
    this.notApplied = false,
  });

  const LandingOutcome._ready(String folderId)
    : this._(folderId: folderId, reason: null, importAnywayOffered: false);

  const LandingOutcome._held(
    String reason, {
    bool importAnywayOffered = false,
    String? seen,
  }) : this._(
         folderId: null,
         reason: reason,
         importAnywayOffered: importAnywayOffered,
         seen: seen,
       );

  /// A folder that is shared and whose audience the person acknowledged: [acknowledge] is what
  /// they saw, written in the transaction that lifts the hold.
  const LandingOutcome._readyAcknowledged(String folderId, String acknowledge)
    : this._(
        folderId: folderId,
        reason: null,
        importAnywayOffered: false,
        acknowledge: acknowledge,
      );

  /// A check that was not applied: the batch is held for a reason of its own,
  /// or the folder it checked is no longer the recorded one.
  const LandingOutcome._notApplied(String reason)
    : this._(
        folderId: null,
        reason: reason,
        importAnywayOffered: false,
        notApplied: true,
      );

  /// The answer to "a new private folder" while the home root is shared: no folder is made. It
  /// is an answer only, never a reason a batch is held for.
  static const parentShared = 'parent_shared';

  /// Set for an outcome that is only an answer: nothing of it is ever written to the queue, so a
  /// reason that is not a hold (`parent_shared`, a send block) cannot become the batch's own.
  final bool notApplied;

  /// The hash of what a `folder_shared` check found, recorded with the hold.
  final String? seen;

  /// The hash to record as acknowledged when the batch is let through.
  final String? acknowledge;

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
    return _guarded(
      batch,
      onlyFor: onlyFor,
      (checked, gate) => _verify(batch, checked, gate),
    );
  }

  Future<LandingOutcome> _verify(
    ImportBatchRow batch,
    _Checked checked,
    _Gate gate, {
    String? acknowledging,
  }) async {
    await gate.pass();
    final root = await files.homeRoot();
    final recorded = checked.folderId;
    if (recorded != null) {
      await gate.pass();
      final info = await files.folder(recorded);
      if (info != null) {
        return _check(
          batch,
          recorded,
          root,
          gate,
          acknowledging: acknowledging,
        );
      }
    }
    return _createAndCheck(batch, root, checked, gate);
  }

  /// The person chose "Import anyway" for the folder a `folder_shared` hold named, having been
  /// shown the audience whose hash is [shown]. The folder is checked again now, and what it finds
  /// shared is acknowledged only if it is exactly [shown] and what the record last saw; the
  /// acknowledgement is written in the transaction that lifts the hold. Anything else (another
  /// share's check recorded another audience since, the folder is shared with more, a new link,
  /// the folder was replaced, a hold for another reason, a check that cannot be completed) holds
  /// again and acknowledges nothing, and the person is asked about what is there now.
  Future<LandingOutcome> importAnyway(
    String batchId, {
    required String shown,
  }) async {
    final batch =
        await queue.batch(batchId) ?? (throw const ImportUnknownBatch());
    if (batch.state != 'held' || batch.reason != 'folder_shared') {
      return LandingOutcome._notApplied(
        batch.state == 'held' ? batch.reason ?? 'held' : 'not_held',
      );
    }
    final seen = (await queue.landingFolder(batch.householdId))?.audienceSeen;
    if (seen == null || seen != shown) {
      // What the person was shown is not what the hold says now: nothing is read or written, and
      // the row shows the hold as it is.
      return const LandingOutcome._notApplied('folder_shared');
    }
    return _guarded(
      batch,
      (checked, gate) => _verify(batch, checked, gate, acknowledging: shown),
    );
  }

  /// The person chose a new private folder: creates the next free name, records
  /// it and checks it like any other.
  Future<LandingOutcome> chooseNewFolder(String batchId) async {
    final batch =
        await queue.batch(batchId) ?? (throw const ImportUnknownBatch());
    return _guarded(batch, (checked, gate) async {
      await gate.pass();
      final root = await files.homeRoot();
      // A folder made under a shared home root is shared with it: no folder is made then, so
      // that each try does not leave an empty one behind that can never be private.
      if (await _isShared(root, gate)) {
        return const LandingOutcome._notApplied(LandingOutcome.parentShared);
      }
      return _createAndCheck(batch, root, checked, gate);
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
    if (outcome.notApplied) return outcome;
    // The queue rechecks both conditions inside the write, because either may
    // have changed while the check was reading.
    final applied = outcome.isReady
        ? await queue.useLandingFolder(
            batch.id,
            folderId: outcome.folderId!,
            verifiedAt: _now(),
            acknowledge: outcome.acknowledge,
          )
        : await queue.holdForLandingFolder(
            batch.id,
            checkedFolder: checked.folderId,
            reason: outcome.reason!,
            now: _now(),
            onlyFor: onlyFor,
            audienceSeen: outcome.seen,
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

  // Whether [node] carries a share or a link; a read that fails throws, as in the check.
  Future<bool> _isShared(String node, _Gate gate) async {
    for (final count in [files.shareCount, files.linkCount]) {
      await gate.pass();
      if (await count(node) > 0) return true;
    }
    return false;
  }

  // Every node from the home root to [id] must answer both share routes with
  // nothing. Anything that cannot be answered counts as unknown, ahead of a
  // found share: a share can be acknowledged, an unknown cannot.
  Future<LandingOutcome> _check(
    ImportBatchRow batch,
    String id,
    String root,
    _Gate gate, {
    String? acknowledging,
  }) async {
    await gate.pass();
    final chain = await files.chain(id);
    if (chain.isEmpty || chain.first != root || chain.last != id) {
      return const LandingOutcome._held('folder_unknown');
    }
    final sharedNodes = <String>[];
    String? unreadable;
    for (final node in chain) {
      var nodeShared = false;
      for (final count in [files.shareCount, files.linkCount]) {
        await gate.pass();
        try {
          if (await count(node) > 0) nodeShared = true;
        } on RemoteAccessDenied {
          unreadable = 'access';
        } on RemoteFailure catch (failure) {
          if (failure.kind == RemoteFailureKind.rateLimited) rethrow;
          unreadable ??= 'folder_unknown';
        }
      }
      if (nodeShared) sharedNodes.add(node);
    }
    if (unreadable != null) return LandingOutcome._held(unreadable);
    if (sharedNodes.isEmpty) return LandingOutcome._ready(id);
    // Something is shared: what exactly decides whether the person's earlier answer still holds.
    final String found;
    try {
      found = await _fingerprint(sharedNodes, gate);
    } on RemoteFailure catch (failure) {
      if (failure.kind == RemoteFailureKind.rateLimited) rethrow;
      // Shared, but the whole of it could not be read: nothing can be acknowledged, so this is
      // an unknown that tries again, never a `folder_shared` with a partial hash.
      return const LandingOutcome._held('folder_unknown');
    }
    final recorded = await queue.landingFolder(batch.householdId);
    if (recorded?.folderId == id && recorded?.audienceAck == found) {
      return LandingOutcome._ready(id);
    }
    if (acknowledging != null && acknowledging == found) {
      return LandingOutcome._readyAcknowledged(id, found);
    }
    return LandingOutcome._held(
      'folder_shared',
      importAnywayOffered: true,
      seen: found,
    );
  }

  // A hash of every share and link on the nodes the counts found shared, and of which node each is
  // on. It holds no name or id in the clear, and is the same for the same audience only.
  Future<String> _fingerprint(List<String> nodes, _Gate gate) async {
    final lines = <String>[];
    for (final node in nodes) {
      await gate.pass();
      for (final entry in await files.audience(node)) {
        lines.add('$node|$entry');
      }
    }
    lines.sort();
    // The version names the fields of a line: a later change of them asks again instead of
    // matching by accident.
    return sha256
        .convert(utf8.encode('audience-v1\n${lines.join('\n')}'))
        .toString();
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
