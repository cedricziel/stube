import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:stube_core/upload.dart';

import 'backup_policy.dart';
import 'ledger_upload_state_store.dart';
import 'native_uploads.dart';

/// The chunk size of a run that has the Wi-Fi to itself: it goes to the system in 32 MiB pieces.
const scheduledWifiChunkBytes = 32 * 1024 * 1024;

/// The chunk size of everything else, and the size a chunk is cut down to after it failed on the
/// network twice: 8 MiB, the SDK's own default.
const smallChunkBytes = defaultUploadChunkBytes;

/// What the [ResumableUploader] of a scheduled run takes as its chunk size: [scheduledWifiChunkBytes]
/// on Wi-Fi, [smallChunkBytes] on mobile data or a line the run knows nothing about. A run the person
/// started with the app open never hands chunks over.
int nativeChunkBytesFor(DeviceConditions conditions) =>
    conditions.network.link == NetworkLink.wifi
    ? scheduledWifiChunkBytes
    : smallChunkBytes;

/// Takes over the append of an upload for the system's background session (the [ChunkHandoff] of a
/// scheduled run). The uploader still creates the upload and asks `HEAD` where it stands; this
/// decides, from the system's journal, what the next bytes are and who sends them:
///
/// * a chunk of the item that still runs: nothing to do, the upload is under way;
/// * a chunk that ended without moving the server's offset to where `HEAD` says it is now (a
///   `401`, a lost connection, a cancel, a transient error): the same chunk is sent again, with a
///   fresh token, because `HEAD` reports the chunk's own first byte; after a second network failure
///   of a chunk longer than [smallChunkBytes] it is cut again at that size instead;
/// * a chunk the server took, whose end is where `HEAD` stands now: it is acknowledged and the next
///   one is cut;
/// * a chunk the server refused for good: it is acknowledged and the item pauses.
///
/// Nothing here is logged: neither the item, the account nor a file name leaves this class.
final class NativeChunkHandoff {
  /// A handoff for the account [accountKey] on the server [server]. [accessToken] is the account's
  /// current token (null: signed out) and is asked for right before a chunk goes out. [policy] is
  /// the person's backup policy, which says which networks a chunk may use.
  NativeChunkHandoff({
    required this.uploads,
    required this.accountKey,
    required this.server,
    required this.accessToken,
    required this.policy,
    Random? random,
  }) : _random = random ?? Random.secure();

  /// The system's sessions.
  final NativeUploads uploads;

  /// The account's key.
  final String accountKey;

  /// The server's origin; the upload's path is resolved against it.
  final Uri server;

  /// The account's access token, or null when it is signed out.
  final Future<String?> Function() accessToken;

  /// The person's policy.
  final BackupPolicy policy;

  final Random _random;

  /// The handoff of [ResumableUploader].
  Future<UploadFailure> call(ChunkHandoffRequest request) async {
    final resource = ItemKeyCodec.decode(request.itemKey).resource;
    final transfer = NativeTransferPolicy.forResource(policy, resource);
    var length = request.length;

    final mine = [
      for (final chunk in await uploads.list(accountKey))
        if (chunk.itemKey == request.itemKey) chunk,
    ];
    if (mine.any((chunk) => chunk.running)) {
      return const UploadFailed(UploadFailureKind.handedOver);
    }
    for (final chunk in mine) {
      if (chunk.offset != request.offset || chunk.result == null) {
        // Behind the server's offset, or sent never: a chunk nobody can use as it is. One that
        // starts where the server stands but has no answer (the app died between writing and
        // sending) is sent as it is.
        if (chunk.offset == request.offset && await _send(chunk)) {
          return const UploadFailed(UploadFailureKind.handedOver);
        }
        await uploads.acknowledge(chunk);
        continue;
      }
      switch (chunk.result!) {
        case NativeRefused(:final status):
          await uploads.acknowledge(chunk);
          return UploadFailed(_refusedAs(status));
        case NativeNetwork()
            when chunk.attempt >= 1 && chunk.length > smallChunkBytes:
          await uploads.acknowledge(chunk);
          length = min(length, smallChunkBytes);
        case _:
          if (await _send(chunk)) {
            return const UploadFailed(UploadFailureKind.handedOver);
          }
          await uploads.acknowledge(chunk);
      }
    }
    return _cut(request, transfer, length);
  }

  /// Drops what the system holds for [itemKey]: its upload is complete or the server holds the
  /// content, so a chunk that still runs is stopped and every chunk and its file goes. What cannot
  /// be dropped now (a task that does not stop in time) is left for the next run's tidying.
  Future<void> release(String itemKey) async {
    final mine = [
      for (final chunk in await uploads.list(accountKey))
        if (chunk.itemKey == itemKey) chunk,
    ];
    if (mine.isEmpty) return;
    final quiet =
        !mine.any((c) => c.running) ||
        await uploads.quiesce(accountKey, itemKey, timeout: _releaseWait);
    if (!quiet) return;
    for (final chunk in mine) {
      await uploads.acknowledge(chunk);
    }
  }

  static const _releaseWait = Duration(seconds: 3);

  Future<bool> _send(NativeChunk chunk) async {
    final token = await accessToken();
    if (token == null) return false;
    return uploads.resubmit(chunk, 'Bearer $token');
  }

  UploadFailureKind _refusedAs(int status) => switch (status) {
    403 => UploadFailureKind.forbidden,
    413 => UploadFailureKind.payloadTooLarge,
    404 || 410 => UploadFailureKind.uploadGone,
    409 || 412 || 416 => UploadFailureKind.offsetMismatch,
    _ => UploadFailureKind.contractViolation,
  };

  /// Writes the next [length] bytes of the request into a chunk file and hands it over.
  Future<UploadFailure> _cut(
    ChunkHandoffRequest request,
    NativeTransferPolicy transfer,
    int length,
  ) async {
    final last = request.last && length == request.length;
    final String directory;
    try {
      directory = await uploads.directory(accountKey, transfer);
    } on NativeBusy {
      return const UploadFailed(UploadFailureKind.handedOver);
    }
    final id = _newId();
    final name = 'chunk-$id';
    final file = File('$directory/$name');
    try {
      final written = await _write(
        file,
        request.source,
        request.offset,
        length,
      );
      if (written != length) {
        await _delete(file);
        return const UploadFailed(UploadFailureKind.sourceChanged);
      }
    } on Object {
      await _delete(file);
      return const UploadFailed(UploadFailureKind.sourceUnreadable);
    }
    final token = await accessToken();
    if (token == null) {
      await _delete(file);
      return const UploadFailed(UploadFailureKind.signInRequired);
    }
    try {
      await uploads.submit(
        accountKey,
        transfer,
        id: id,
        itemKey: request.itemKey,
        file: name,
        url: server.resolve(request.path).toString(),
        offset: request.offset,
        length: length,
        headers: {
          'Upload-Offset': '${request.offset}',
          'Upload-Complete': last ? '?1' : '?0',
          'Content-Type': 'application/partial-upload',
        },
        authorization: 'Bearer $token',
      );
    } on NativeBusy {
      // The platform deleted the file: the account has as much in the system's hands as it takes.
      return const UploadFailed(UploadFailureKind.handedOver);
    }
    return const UploadFailed(UploadFailureKind.handedOver);
  }

  Future<int> _write(
    File file,
    UploadSource source,
    int offset,
    int length,
  ) async {
    var count = 0;
    final sink = file.openWrite();
    try {
      await sink.addStream(
        source.open(offset, length).map((bytes) {
          count += bytes.length;
          return bytes;
        }),
      );
    } finally {
      await sink.close();
    }
    return count;
  }

  Future<void> _delete(File file) async {
    try {
      await file.delete();
    } on Object {
      // A file that is not there is what was wanted.
    }
  }

  String _newId() {
    final bytes = [for (var i = 0; i < 16; i++) _random.nextInt(256)];
    return [for (final b in bytes) b.toRadixString(16).padLeft(2, '0')].join();
  }
}

/// A [ResumableUploader] for a scheduled run: it hands appends to [handoff], and when an upload
/// is complete (or the server held the content all along) it releases the chunks the system still
/// keeps for the item, which are a second copy of the photo.
final class NativeHandoffUploader implements ResumableUploader {
  /// Wraps [inner], which must have been made with `handoff: handoff.call`.
  NativeHandoffUploader(this._inner, this._handoff);

  final ResumableUploader _inner;
  final NativeChunkHandoff _handoff;

  @override
  int get chunkBytes => _inner.chunkBytes;

  @override
  Future<UploadResult> upload({
    required String itemKey,
    required String blake3,
    required int size,
    required UploadSource source,
    Future<void>? cancel,
    PresenceChecked? presence,
    void Function(int bytes)? onProgress,
  }) async {
    final result = await _inner.upload(
      itemKey: itemKey,
      blake3: blake3,
      size: size,
      source: source,
      cancel: cancel,
      presence: presence,
      onProgress: onProgress,
    );
    if (result is UploadCompleted || result is UploadAlreadyPresent) {
      try {
        await _handoff.release(itemKey);
      } on Object {
        // The next run's tidying finds them.
      }
    }
    return result;
  }

  @override
  Future<PresenceResult> checkPresence(
    Iterable<String> blake3, {
    Future<void>? cancel,
  }) => _inner.checkPresence(blake3, cancel: cancel);
}
