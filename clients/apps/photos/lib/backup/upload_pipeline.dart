import 'dart:async';

import 'package:stube_core/upload.dart';

import 'backup_ledger.dart';
import 'backup_problem.dart';
import 'ledger_upload_state_store.dart';
import 'staged_copies.dart';

/// What a backup asks of the Files side to turn uploaded content into a file (mobile-apps D6,
/// step 5; the Files adapter is 13.3).
abstract interface class BackupLinker {
  /// Creates, or finds, the Files entry for [request]. Must be safe to call again for the same
  /// request: a lost answer is asked twice.
  Future<LinkResult> link(LinkRequest request);
}

/// One file to create from content the server holds.
final class LinkRequest {
  /// A request to link [key]'s content under [name].
  const LinkRequest({
    required this.key,
    required this.name,
    required this.blake3,
    required this.size,
    required this.modifiedAt,
    this.claimExpiresAt,
  });

  /// The ledger row.
  final AssetKey key;

  /// The file name to create (the resource's own, or the dated edited name).
  final String name;

  /// The content's BLAKE3, 64 lowercase hex digits.
  final String blake3;

  /// The content's size in bytes.
  final int size;

  /// When the library item was last modified.
  final DateTime modifiedAt;

  /// When the account's claim on the content lapses, when this run learned it.
  final DateTime? claimExpiresAt;
}

/// What the Files side answered.
sealed class LinkResult {
  const LinkResult();
}

/// The file exists: [fileId] under [fileName] (which may differ from the one asked for).
final class Linked extends LinkResult {
  /// A finished link.
  const Linked({required this.fileId, required this.fileName});

  /// The Files entry's global id.
  final String fileId;

  /// Its name.
  final String fileName;
}

/// Not now (a lost connection, a busy server); nothing is wrong with the item.
final class LinkLater extends LinkResult {
  /// Try again, after [wait] when the server said how long.
  const LinkLater({this.wait});

  /// How long, when known.
  final Duration? wait;
}

/// The backup cannot go on until the person acts (the device folder was deleted, access was
/// withdrawn). [reason] is a fixed code.
final class LinkPaused extends LinkResult {
  /// A pause for [reason].
  const LinkPaused(this.reason);

  /// A problem code such as `folder-deleted` or `access-denied`.
  final String reason;
}

/// How one item's turn through the pipeline ended. Nothing here is thrown: the caller decides
/// what to do next.
sealed class ItemOutcome {
  const ItemOutcome();
}

/// The file exists and the row is `done`; the staged copy is removed.
final class ItemBackedUp extends ItemOutcome {
  /// Done as [fileId].
  const ItemBackedUp(this.fileId);

  /// The Files entry's global id.
  final String fileId;
}

/// Nothing is wrong with the item: try it again after [wait] (the backoff, or what the Files
/// side asked for). The row, the copy and the stored upload are kept; nothing counts against
/// the item.
final class ItemWaiting extends ItemOutcome {
  /// Wait [wait].
  const ItemWaiting(this.wait);

  /// How long.
  final Duration wait;
}

/// The server refused for good (a 403, a signed-out account, a size over its limit, anything
/// outside the protocol), or the Files side asked for a pause: the person or a later run
/// decides what happens next. [reason] is a fixed code (`upload-refused` or a link pause such
/// as `folder-deleted`). The row, its copy and its stored upload are kept.
final class ItemPaused extends ItemOutcome {
  /// A pause with [reason].
  const ItemPaused(this.reason);

  /// Why.
  final String reason;
}

/// The item counted one failed attempt and is back to `pending` for a new read (or `failed`
/// after the third); its copy is removed.
final class ItemFailed extends ItemOutcome {
  /// Failed with [problem]; [row] is the ledger row afterwards.
  const ItemFailed(this.problem, this.row);

  /// The problem code kept on the row.
  final String problem;

  /// The row as it stands.
  final AssetRow row;
}

/// The caller cancelled; the row, the copy and the stored upload are kept.
final class ItemCancelled extends ItemOutcome {
  /// A cancelled turn.
  const ItemCancelled();
}

/// The staged copy is gone or not the size the row hashed, so the row is `pending` again and
/// the next scan-and-stage pass reads it anew. No attempt is counted.
final class ItemRestage extends ItemOutcome {
  /// A row released for staging.
  const ItemRestage();
}

/// The row is not one the pipeline takes (it is `pending`, `hashing`, `done` and so on).
final class ItemNotReady extends ItemOutcome {
  /// A row in [status].
  const ItemNotReady(this.status);

  /// What the row said.
  final String status;
}

/// The uploader's turn on one item: from a staged copy the receiver holds to a `done` row
/// (mobile-apps D6, steps 3 to 6).
///
/// [upload] takes the row `uploading` (what `stageBackup` leaves), finds its copy through
/// [StagedCopies], and lets the [ResumableUploader] check, create, append and resume, its state
/// kept in the ledger by a `LedgerUploadStateStore`. The row goes `linking` once the server
/// holds the content (also when it already did and nothing was sent), the [BackupLinker]
/// makes the file, and `markDone` records it and the copy is removed. A row found `linking`
/// goes straight to the link: the bytes are not needed again.
///
/// Waiting is returned, never done here: the run decides when to ask again, and how many
/// items go at once. A failure the uploader calls retryable (a lost connection, a 5xx, a busy
/// upload, a refused token to try again) is [ItemWaiting] after the backoff; any other is
/// [ItemPaused]. The server-specific answers (`Retry-After`, a full store, a 413) are 14.2's. A digest mismatch is retried once under a new upload; the second one
/// counts an attempt and removes the copy.
final class UploadPipeline {
  /// A pipeline for [deviceId]'s rows in [ledger]. [uploader] must keep its state in
  /// `LedgerUploadStateStore(ledger, deviceId)`.
  UploadPipeline({
    required this.ledger,
    required this.deviceId,
    required this.uploader,
    required this.linker,
    required this.copies,
    this.backoff = const BackupBackoff(),
    double Function()? jitter,
  }) : _jitter = jitter ?? (() => 0.5);

  /// The device's ledger.
  final BackupLedger ledger;

  /// The device whose rows these are.
  final String deviceId;

  /// The resumable uploader of the SDK.
  final ResumableUploader uploader;

  /// The Files side.
  final BackupLinker linker;

  /// Where the staged copies are.
  final StagedCopies copies;

  /// The retry schedule.
  final BackupBackoff backoff;
  final double Function() _jitter;

  /// Takes the item [localId]/[resource] as far as it will go. [name] is the file name to
  /// create (the one `stageBackup` handed over with the copy); [attempt] counts the retries of
  /// this item's requests so far, for the backoff.
  ///
  /// Completing [cancel] stops the request in flight and returns [ItemCancelled].
  Future<ItemOutcome> upload(
    AssetKey key, {
    required String name,
    int attempt = 0,
    Future<void>? cancel,
  }) async {
    final row = await ledger.asset(key);
    if (row == null) return const ItemNotReady('unknown');
    if (row.status == 'linking') {
      return _link(row, name, attempt, null);
    }
    if (row.status != 'uploading') return ItemNotReady(row.status);
    final copy = await copies.find(row);
    if (copy == null) {
      await ledger.releaseHash(key);
      return const ItemRestage();
    }

    final blake3 = row.blake3!;
    final size = row.size!;
    var mismatches = 0;
    while (true) {
      final result = await uploader.upload(
        itemKey: ItemKeyCodec.encode(key.localId, key.resource),
        blake3: blake3,
        size: size,
        source: copy.asUploadSource(),
        cancel: cancel,
      );
      switch (result) {
        case UploadCompleted(:final completion):
          return _link(row, name, attempt, completion.claimExpiresAt);
        case UploadAlreadyPresent(:final claimExpiresAt):
          return _link(row, name, attempt, claimExpiresAt);
        case UploadFailure():
          if (result.kind == UploadFailureKind.digestMismatch &&
              ++mismatches < 2) {
            continue;
          }
          return _failed(key, result, attempt);
      }
    }
  }

  Future<ItemOutcome> _link(
    AssetRow row,
    String name,
    int attempt,
    DateTime? claimExpiresAt,
  ) async {
    final key = AssetKey(
      deviceId: row.deviceId,
      localId: row.localId,
      resource: row.resource,
    );
    if (row.status == 'uploading') await ledger.markLinking(key);
    final result = await linker.link(
      LinkRequest(
        key: key,
        name: name,
        blake3: row.blake3!,
        size: row.size!,
        modifiedAt: DateTime.fromMillisecondsSinceEpoch(
          row.modifiedAt,
          isUtc: true,
        ),
        claimExpiresAt: claimExpiresAt,
      ),
    );
    switch (result) {
      case Linked(:final fileId, :final fileName):
        await ledger.markDone(key, fileId: fileId, fileName: fileName);
        await copies.discard(key);
        return ItemBackedUp(fileId);
      case LinkLater(:final wait):
        return ItemWaiting(wait ?? backoff.delay(attempt, jitter: _jitter));
      case LinkPaused(:final reason):
        return ItemPaused(reason);
    }
  }

  Future<ItemOutcome> _failed(
    AssetKey key,
    UploadFailure failure,
    int attempt,
  ) async {
    if (failure.kind == UploadFailureKind.cancelled) {
      return const ItemCancelled();
    }
    switch (failure.kind) {
      case UploadFailureKind.digestMismatch:
        return _countedFailure(key, 'digest-mismatch');
      case UploadFailureKind.sourceChanged:
        return _countedFailure(key, 'source-changed');
      case UploadFailureKind.sourceUnreadable:
        return _countedFailure(key, 'read-failed');
      default:
        return failure.retryable
            ? ItemWaiting(backoff.delay(attempt, jitter: _jitter))
            : const ItemPaused('upload-refused');
    }
  }

  Future<ItemOutcome> _countedFailure(AssetKey key, String problem) async {
    await ledger.recordFailure(key, problem: problem);
    await copies.discard(key);
    return ItemFailed(problem, (await ledger.asset(key))!);
  }
}
