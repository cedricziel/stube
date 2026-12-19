import 'package:stube_core/upload.dart';

import 'files_links.dart';
import 'import_queue.dart';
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

  /// The item was restaged while the step ran; nothing was written.
  stale,

  /// The item is not in `linking`, or has no landing folder to link into.
  notDue,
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
final class ImportLinker {
  /// A linker over [queue]'s items, calling [files].
  ImportLinker({
    required this.queue,
    required this.files,
    DateTime Function()? now,
  }) : _now = now ?? DateTime.now;

  /// The queue the outcome is written to.
  final ImportQueue queue;

  /// The Files calls.
  final FilesLinks files;

  final DateTime Function() _now;

  /// Links [itemId], which must be in `linking` in a batch with a landing
  /// folder. Every write names the create key the item had when the step began.
  Future<LinkOutcome> link(String itemId) async {
    final item = await queue.item(itemId) ?? (throw const ImportUnknownItem());
    final batch = await queue.batch(item.batchId);
    final folder = batch?.landingFolder;
    final blake3 = item.blake3;
    if (item.state != 'linking' || folder == null || blake3 == null) {
      return const LinkOutcome(LinkResult.notDue);
    }
    final run = _Run(this, item, folder, blake3);
    return run.start();
  }
}

// One run of the link step for one item.
final class _Run {
  _Run(this.linker, this.item, this.folder, this.blake3);

  final ImportLinker linker;
  final ImportItemRow item;
  final String folder;
  final String blake3;

  ImportQueue get queue => linker.queue;
  FilesLinks get files => linker.files;

  String get _key => item.createKey;

  Future<LinkOutcome> start() async {
    // Once the rename body has a key it is the body in play: the fail body was
    // answered with a conflict that the rename resolves.
    final rename = item.createKeyRename != null;
    return _send(rename ? OnConflict.rename : OnConflict.fail);
  }

  Future<LinkOutcome> _send(OnConflict mode) async {
    final key = mode == OnConflict.rename
        ? await queue.renameKeyFor(item.id)
        : item.createKey;
    final response = await files.createFile(
      CreateFileRequest(
        parent: folder,
        name: item.displayName,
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

  // 409: what holds the name decides, and only a file is ever read.
  Future<LinkOutcome> _conflict(LinkConflict conflict) async {
    if (conflict.isFolder) return _send(OnConflict.rename);
    final LinkedNode? node;
    try {
      node = await files.node(conflict.existing);
    } on RemoteAccessDenied {
      return _hold('existing_unreadable');
    } on RemoteFailure {
      return _retry('unavailable');
    }
    if (node != null && !node.isFolder && node.blake3 == blake3) {
      return _linked(node.id, existing: true);
    }
    return _send(OnConflict.rename);
  }

  Future<LinkOutcome> _rejected(UploadFailure failure, OnConflict mode) async {
    if (failure case UploadServerFailure(:final status, :final problemType)) {
      if (status == 404) return _needsUpload();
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
    return _apply(actionFor(failure, attempts: item.attempts));
  }

  // 422: the server saw this key with another body. The earlier request may
  // have created the file, so read the landing folder before deciding anything.
  Future<LinkOutcome> _reResolve(OnConflict mode) async {
    final List<LinkedNode> children;
    try {
      children = await files.children(folder);
    } on RemoteAccessDenied {
      return _hold('access');
    } on RemoteFailure {
      return _retry('unavailable');
    }
    for (final node in children) {
      if (!node.isFolder && node.blake3 == blake3) {
        return _linked(node.id, existing: true);
      }
    }
    final sameName = children.any((n) => n.name == item.displayName);
    if (sameName && mode == OnConflict.fail) {
      return _send(OnConflict.rename);
    }
    return _hold('unconfirmed');
  }

  Future<LinkOutcome> _linked(String fileId, {required bool existing}) async {
    final write = await queue.recordLinked(
      item.id,
      ifCreateKey: _key,
      fileId: fileId,
    );
    if (write == PlanWrite.stale) return const LinkOutcome(LinkResult.stale);
    return LinkOutcome(
      existing ? LinkResult.linkedExisting : LinkResult.linked,
      fileId: fileId,
    );
  }

  Future<LinkOutcome> _needsUpload() async {
    final write = await queue.sendToUpload(item.id, ifCreateKey: _key);
    return write == PlanWrite.stale
        ? const LinkOutcome(LinkResult.stale)
        : const LinkOutcome(LinkResult.needsUpload);
  }

  Future<LinkOutcome> _hold(String reason) async {
    final write = await queue.holdStep(
      item.id,
      ifCreateKey: _key,
      reason: reason,
    );
    return write == PlanWrite.stale
        ? const LinkOutcome(LinkResult.stale)
        : LinkOutcome(LinkResult.held, reason: reason);
  }

  Future<LinkOutcome> _retry(String reason) =>
      _apply(StepRetry(reason, backoff(item.attempts)));

  Future<LinkOutcome> _apply(StepAction action) async {
    switch (action) {
      case StepHold(:final reason):
        return _hold(reason);
      case StepSkip(:final reason):
        final write = await queue.skipStep(
          item.id,
          ifCreateKey: _key,
          reason: reason,
        );
        return write == PlanWrite.stale
            ? const LinkOutcome(LinkResult.stale)
            : LinkOutcome(LinkResult.skipped, reason: reason);
      case StepWaitForSignIn():
        return _park('sign_in_required', null);
      case StepRetry(:final reason, :final after):
        return _park(reason, linker._now().add(after));
    }
  }

  Future<LinkOutcome> _park(String reason, DateTime? retryAt) async {
    final write = await queue.parkStep(
      item.id,
      ifCreateKey: _key,
      reason: reason,
      retryAt: retryAt,
    );
    return write == PlanWrite.stale
        ? const LinkOutcome(LinkResult.stale)
        : LinkOutcome(LinkResult.waiting, reason: reason, retryAt: retryAt);
  }
}
