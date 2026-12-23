import 'dart:math';

import 'package:stube_core/upload.dart';

import 'files_links.dart';
import 'import_groups.dart';
import 'import_queue.dart';
import 'landing_folder.dart';
import 'remote_access.dart';
import 'step_failure.dart';

/// What one run of the link step did for an item.
enum LinkResult {
  /// The Files entry exists; the item is `done` or `waiting_asset`.
  linked,

  /// A file with the same bytes already had the name: it is the item's file.
  linkedExisting,

  /// The server holds no claim on the bytes: the item goes back to uploading.
  needsUpload,

  /// The step waits ([LinkOutcome.reason], [LinkOutcome.retryAt]).
  waiting,

  /// The step needs the person ([LinkOutcome.reason]).
  held,

  /// The server will never take the item; it is left out ([LinkOutcome.reason]).
  skipped,

  /// The item changed while the step ran (restaged, other landing folder,
  /// other keys, or decided another way); nothing was written or sent.
  stale,

  /// The item is not in `linking`, or has no landing folder to link into.
  notDue,

  /// The batch may not import now ([LinkOutcome.reason]: its hold, an
  /// unverified folder); no request was made.
  blocked,
}

/// The result of [ImportLinker.link].
final class LinkOutcome {
  /// An outcome of [result].
  const LinkOutcome(this.result, {this.fileId, this.reason, this.retryAt});

  /// What happened.
  final LinkResult result;

  /// The file the item is, when linked.
  final String? fileId;

  /// The named cause, when waiting or held.
  final String? reason;

  /// When a waiting step is due again; null for a wait with no time.
  final DateTime? retryAt;
}

/// Creates the Files entry of an item whose bytes the server holds (design D1
/// step 6), with the idempotency and conflict rules of D5.
///
/// The create body is fixed per key: the `fail` body under `create_key`, the
/// `rename` body under `create_key_rename`, each stored before it is sent. A
/// retry sends the same key, so a lost answer is replayed, never doubled. A key
/// is never rotated and the request resent blindly: after `422
/// idempotency-key-reused` the landing folder is read first, because the
/// earlier request may have created the file. `replace` is never sent.
///
/// Every request is claimed first ([ImportQueue.claimStep]), in one transaction
/// with the checks that let it go: the item is still the one the step began
/// with, the batch is not held, its folder is verified, and nothing the item
/// waits for is due. Every write of the step names that item, so a late answer
/// for an item that was restaged, re-keyed or moved to another folder writes
/// nothing and triggers no request.
final class ImportLinker {
  /// A linker over [queue]'s items, calling [files], and [landing] to check the
  /// folder again when the server says a blob is missing.
  ImportLinker({
    required this.queue,
    required this.files,
    required this.landing,
    DateTime Function()? now,
    double Function()? jitter,
  }) : _now = now ?? DateTime.now,
       _jitter = jitter ?? Random().nextDouble;

  /// The queue the outcome is written to.
  final ImportQueue queue;

  /// The Files calls.
  final FilesLinks files;

  /// The landing folder check.
  final LandingFolders landing;

  final DateTime Function() _now;
  final double Function() _jitter;

  /// Links [itemId], which must be in `linking` in a batch with a landing
  /// folder.
  Future<LinkOutcome> link(String itemId) async {
    final item = await queue.item(itemId) ?? (throw const ImportUnknownItem());
    final batch = await queue.batch(item.batchId);
    final folder = batch?.landingFolder;
    final blake3 = item.blake3;
    if (item.state != 'linking' || folder == null || blake3 == null) {
      return const LinkOutcome(LinkResult.notDue);
    }
    final run = _Run(this, item, StepIdentity.of(item, batch), folder, blake3);
    try {
      return await run.start();
    } on ImportStaleGeneration {
      // The account signed out and in again while the step ran: the handle is
      // from the old generation, so the late answer is dropped.
      return const LinkOutcome(LinkResult.stale);
    }
  }
}

// One run of the link step for one item.
final class _Run {
  _Run(this.linker, this.item, this.identity, this.folder, this.blake3);

  final ImportLinker linker;
  ImportItemRow item;
  final String folder;
  final String blake3;

  // What every claim and write of this run names; changes only when this run
  // draws the rename key or replaces the keys itself.
  StepIdentity identity;

  ImportQueue get queue => linker.queue;

  // Every read of Files this run makes (each page of a listing, each node)
  // asks the gate again first; a denial ends the run with nothing held,
  // renamed or written. The create itself is gated by its claim.
  late final FilesLinks files = _GatedFiles(linker.files, () async {
    final reason = await queue.sendBlockFor(item.batchId);
    if (reason != null) throw SendDenied(reason);
  });

  static const _stale = LinkOutcome(LinkResult.stale);

  Future<LinkOutcome> start() async {
    try {
      final planned = await _planGroupNames();
      if (planned != null) return planned;
      // Once the rename body has a key it is the body in play: the fail body
      // was answered with a conflict that the rename resolves.
      final rename = item.createKeyRename != null;
      return await _send(rename ? OnConflict.rename : OnConflict.fail);
    } on SendDenied catch (denied) {
      return LinkOutcome(LinkResult.waiting, reason: denied.reason);
    }
  }

  // A Live Photo's parts keep the same stem: when a name of the group is taken
  // in the landing folder, every unsent part (a held or failed one that will be
  // retried included) takes the same ` (n)` suffix, decided once, before the
  // first part is sent (D9). A part that is already claimed fixes the names: a
  // body is fixed once it is sent. The names are committed together, and only
  // if nothing the plan was made from changed while the folder was read.
  Future<LinkOutcome?> _planGroupNames() async {
    final groupId = item.groupId;
    if (groupId == null) return null;
    final snapshot = await queue.groupNameSnapshot(item.batchId, groupId);
    if (snapshot == null) return null;
    // Nothing is read for a step that would not go: the claim says so first.
    final peek = await queue.claimStep(
      item.id,
      identity: identity,
      from: 'linking',
      now: linker._now(),
      body: item.createKeyRename == null ? CreateBody.fail : CreateBody.rename,
      peek: true,
    );
    if (peek.kind != SendClaimKind.go) return null;
    final List<LinkedNode> children;
    try {
      children = await allChildren(files, folder);
    } on RemoteAccessDenied {
      return _hold('access');
    } on RemoteFailure catch (failure) {
      return _unreachable(failure);
    } on ListingIncomplete {
      // Names that are not all known cannot be avoided: nothing is renamed or
      // sent on a partial listing.
      return _retry('unavailable');
    }
    final renamed = sharedSuffixNames(
      {for (final e in snapshot.parts.entries) e.key: e.value.displayName},
      {for (final c in children) c.name},
    );
    if (renamed == null) return null;
    // A plan that is no longer the current one writes nothing and sends
    // nothing; the next run plans again.
    if (!await queue.commitGroupNames(snapshot, renamed)) return _stale;
    item = await queue.item(item.id) ?? item;
    return null;
  }

  // A conflict for a part of a Live Photo cannot be resolved by renaming that
  // part alone: the stems would split. The part is held for the person; the
  // others wait for the decision. A single item takes the next free name.
  Future<LinkOutcome> _renameOrHold() async {
    final groupId = item.groupId;
    if (groupId != null) {
      final parts = await queue.groupItems(item.batchId, groupId);
      if (parts.length > 1) return _hold('name_conflict');
    }
    return _send(OnConflict.rename);
  }

  Future<LinkOutcome> _send(OnConflict mode) async {
    final rename = mode == OnConflict.rename;
    final claim = await queue.claimStep(
      item.id,
      identity: identity,
      from: 'linking',
      now: linker._now(),
      body: rename ? CreateBody.rename : CreateBody.fail,
      expectName: item.displayName,
    );
    switch (claim.kind) {
      case SendClaimKind.stale:
        return _stale;
      case SendClaimKind.notDue:
        return const LinkOutcome(LinkResult.notDue);
      case SendClaimKind.blocked:
        return LinkOutcome(LinkResult.blocked, reason: claim.reason);
      case SendClaimKind.waiting:
        return LinkOutcome(
          LinkResult.waiting,
          reason: claim.reason,
          retryAt: claim.retryAt,
        );
      case SendClaimKind.reconcile:
        return _reconcile(claim.oldParent!);
      case SendClaimKind.go:
        break;
    }
    final key = claim.key!;
    if (rename) identity = identity.withRenameKey(key);
    final response = await files.createFile(
      CreateFileRequest(
        parent: folder,
        name: claim.name!,
        blob: blake3,
        mediaType: item.mediaType,
        onConflict: mode,
      ),
      idempotencyKey: key,
    );
    switch (response) {
      case LinkCreated(:final fileId):
        return _linked(fileId, existing: false);
      case LinkConflict():
        return mode == OnConflict.fail
            ? _conflict(response)
            : _hold('unconfirmed');
      case LinkRejected(:final failure):
        return _rejected(failure, mode);
    }
  }

  // A create was claimed for another folder than the batch has now: the
  // request of the old body may have been carried out, so the old folder is
  // read before anything is sent anywhere else. Nothing of the item there:
  // the keys are replaced and the item starts over for the new folder. Anything
  // of it there, or no answer: the person decides.
  Future<LinkOutcome> _reconcile(String oldParent) async {
    final List<LinkedNode> children;
    try {
      children = await allChildren(files, oldParent);
    } on RemoteAccessDenied {
      return _hold('unconfirmed');
    } on RemoteFailure catch (failure) {
      // A refusal for pace says nothing of the folder: ask again.
      return failure.kind == RemoteFailureKind.rateLimited
          ? _unreachable(failure)
          : _hold('unconfirmed');
    } on ListingIncomplete {
      return _hold('unconfirmed');
    }
    if (children.any((n) => !n.isFolder && n.blake3 == blake3)) {
      return _hold('unconfirmed');
    }
    final next = await queue.replaceKeysForParent(
      item.id,
      identity: identity,
      oldParent: oldParent,
    );
    if (next == null) return _stale;
    identity = next;
    return _send(OnConflict.fail);
  }

  // Every follow-up that reads Files or writes a batch-level hold comes after
  // an await, so the item may have been restaged, the folder replaced or the
  // batch held meanwhile. The claim is read again, without drawing a key, and
  // only the same, still eligible step goes on.
  Future<LinkOutcome?> _ineligible(OnConflict mode) async {
    final claim = await queue.claimStep(
      item.id,
      identity: identity,
      from: 'linking',
      now: linker._now(),
      body: mode == OnConflict.rename ? CreateBody.rename : CreateBody.fail,
      peek: true,
    );
    return switch (claim.kind) {
      SendClaimKind.go => null,
      SendClaimKind.notDue => const LinkOutcome(LinkResult.notDue),
      SendClaimKind.blocked => LinkOutcome(
        LinkResult.blocked,
        reason: claim.reason,
      ),
      SendClaimKind.waiting => LinkOutcome(
        LinkResult.waiting,
        reason: claim.reason,
        retryAt: claim.retryAt,
      ),
      SendClaimKind.stale || SendClaimKind.reconcile => _stale,
    };
  }

  // 409: what holds the name decides, and only a file is ever read.
  Future<LinkOutcome> _conflict(LinkConflict conflict) async {
    if (conflict.isFolder) return _renameOrHold();
    final gone = await _ineligible(OnConflict.fail);
    if (gone != null) return gone;
    final LinkedNode? node;
    try {
      node = await files.node(conflict.existing);
    } on RemoteAccessDenied {
      return _hold('existing_unreadable');
    } on RemoteFailure catch (failure) {
      return _unreachable(failure);
    }
    if (node != null && !node.isFolder && node.blake3 == blake3) {
      // The bytes are the item's, but the name was taken in the folder this
      // create asked for: a file that sits anywhere else, or whose parent the
      // answer does not say, is not that file, and the same key would only
      // replay this 409. The person decides.
      if (node.parent != folder) return _hold('existing_unreadable');
      return _linked(node.id, existing: true);
    }
    return _renameOrHold();
  }

  Future<LinkOutcome> _rejected(UploadFailure failure, OnConflict mode) async {
    if (failure case UploadServerFailure(:final status, :final problemType)) {
      // Only the server's own not-found says nothing was created (the blob has no claim, or the
      // folder is not visible): a 404 of anything in front of it says nothing about the key.
      if (status == 404 && problemType == _serverNotFound) {
        return _notFound(mode);
      }
      // The server keeps the answer it gave to a key and replays it, a refusal included: the
      // create that follows a retry, once the right is back, is a new request.
      if (status == 403) return _refused(mode);
      if (status == 409 && problemType.endsWith(':conflict')) {
        return _retry('in_flight');
      }
      if (status == 409 &&
          (problemType.endsWith('files:not-a-folder') ||
              problemType.endsWith('files:too-deep'))) {
        return _hold('landing_folder');
      }
      if (status == 422 && problemType.endsWith('idempotency-key-reused')) {
        return _reResolve(mode);
      }
    }
    return _apply(
      actionFor(failure, attempts: item.attempts, jitter: linker._jitter),
    );
  }

  static const _serverNotFound = 'urn:stube:problem:not-found';

  // The create was refused for the caller's rights: the item is held for them, and the key of the
  // body that was refused is replaced so the answer is not replayed once the right is back.
  Future<LinkOutcome> _refused(OnConflict mode) async {
    final write = await queue.holdStep(
      item.id,
      identity: identity,
      step: 'linking',
      reason: 'access',
      replacing: mode == OnConflict.rename
          ? CreateBody.rename
          : CreateBody.fail,
    );
    return write == PlanWrite.applied
        ? const LinkOutcome(LinkResult.held, reason: 'access')
        : _stale;
  }

  // 404 says the parent is not visible or the blob is not claimed, and the
  // server does not say which. The folder is checked first: a folder that is
  // gone or no longer fine holds the batch and sends nothing back to upload;
  // only a fine folder makes it the blob, and then only a few times. A check
  // that replaced the folder moved the batch, so the write below is stale.
  Future<LinkOutcome> _notFound(OnConflict mode) async {
    final gone = await _ineligible(mode);
    if (gone != null) return gone;
    final checked = await linker.landing.prepare(
      item.batchId,
      onlyFor: ItemGuard(item.id, identity),
    );
    if (checked.isSuperseded) return _stale;
    if (!checked.isReady) {
      return LinkOutcome(LinkResult.blocked, reason: checked.reason);
    }
    final body = mode == OnConflict.rename
        ? CreateBody.rename
        : CreateBody.fail;
    switch (await queue.sendToUpload(item.id, identity: identity, body: body)) {
      case UploadSend.sent:
        return const LinkOutcome(LinkResult.needsUpload);
      case UploadSend.held:
        return const LinkOutcome(LinkResult.held, reason: 'blob_missing');
      case UploadSend.stale:
        return _stale;
    }
  }

  // 422: the server saw this key with another body. The earlier request may
  // have created the file, so read the landing folder before deciding anything.
  Future<LinkOutcome> _reResolve(OnConflict mode) async {
    final gone = await _ineligible(mode);
    if (gone != null) return gone;
    final List<LinkedNode> children;
    try {
      children = await allChildren(files, folder);
    } on RemoteAccessDenied {
      return _hold('access');
    } on RemoteFailure catch (failure) {
      return _unreachable(failure);
    } on ListingIncomplete {
      return _hold('unconfirmed');
    }
    for (final node in children) {
      if (!node.isFolder && node.blake3 == blake3) {
        return _linked(node.id, existing: true);
      }
    }
    final sameName = children.any((n) => n.name == item.displayName);
    if (sameName && mode == OnConflict.fail) {
      return _renameOrHold();
    }
    return _hold('unconfirmed');
  }

  Future<LinkOutcome> _linked(String fileId, {required bool existing}) async {
    final write = await queue.recordLinked(
      item.id,
      identity: identity,
      fileId: fileId,
    );
    if (write != PlanWrite.applied) return _stale;
    return LinkOutcome(
      existing ? LinkResult.linkedExisting : LinkResult.linked,
      fileId: fileId,
    );
  }

  Future<LinkOutcome> _hold(String reason) async {
    final write = await queue.holdStep(
      item.id,
      identity: identity,
      step: 'linking',
      reason: reason,
    );
    return write == PlanWrite.applied
        ? LinkOutcome(LinkResult.held, reason: reason)
        : _stale;
  }

  // A server that could not be asked: a refusal for pace waits as long as the server says and is
  // not a failed attempt of the item; anything else backs off.
  Future<LinkOutcome> _unreachable(RemoteFailure failure) =>
      failure.kind == RemoteFailureKind.rateLimited
      ? _apply(
          StepRetry(
            ImportQueue.rateLimited,
            failure.retryAfter ?? const Duration(seconds: 1),
          ),
        )
      : _retry('unavailable');

  Future<LinkOutcome> _retry(String reason) =>
      _apply(StepRetry(reason, backoff(item.attempts, jitter: linker._jitter)));

  Future<LinkOutcome> _apply(StepAction action) async {
    switch (action) {
      case StepHold(:final reason):
        return _hold(reason);
      case StepSkip(:final reason):
        final write = await queue.skipStep(
          item.id,
          identity: identity,
          step: 'linking',
          reason: reason,
        );
        return write == PlanWrite.applied
            ? LinkOutcome(LinkResult.skipped, reason: reason)
            : _stale;
      case StepWaitForSignIn():
        return _park(ImportQueue.signInWait, null);
      case StepRetry(:final reason, :final after):
        return _park(reason, linker._now().add(after));
    }
  }

  Future<LinkOutcome> _park(String reason, DateTime? retryAt) async {
    final write = await queue.parkStep(
      item.id,
      identity: identity,
      step: 'linking',
      reason: reason,
      retryAt: retryAt,
    );
    return write == PlanWrite.applied
        ? LinkOutcome(LinkResult.waiting, reason: reason, retryAt: retryAt)
        : _stale;
  }
}

// [FilesLinks] that runs [gate] before every read.
final class _GatedFiles implements FilesLinks {
  _GatedFiles(this._files, this._gate);

  final FilesLinks _files;
  final Future<void> Function() _gate;

  @override
  Future<LinkResponse> createFile(
    CreateFileRequest request, {
    required String idempotencyKey,
  }) => _files.createFile(request, idempotencyKey: idempotencyKey);

  @override
  Future<LinkedNode?> node(String id) async {
    await _gate();
    return _files.node(id);
  }

  @override
  Future<ChildrenPage> children(String folderId, {String? cursor}) async {
    await _gate();
    return _files.children(folderId, cursor: cursor);
  }
}
