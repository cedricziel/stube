import 'package:stube_core/upload.dart';

import 'native_uploads.dart';

/// A [ResumableUploader] for a run the person started with the app open: before it asks `HEAD` and
/// sends bytes itself for an item, the system's tasks for that item are stopped and their chunks
/// dropped, so the app and a background session never append to one upload at once. The offset the
/// server reports then is the truth the upload goes on from.
///
/// A task that has not ended within the wait, or that cannot be told to stop, leaves the item
/// `busy`: nothing was written to its
/// upload, and the run comes back to it by itself like to any retryable item. A journal that cannot
/// be read is not a reason to stop the person's backup: the server refuses an append at the wrong
/// offset, which the uploader already handles.
final class QuiescedResumableUploader implements ResumableUploader {
  /// Wraps [inner] for the account [accountKey]; [uploads] is the system's sessions.
  QuiescedResumableUploader(
    this._inner,
    this._uploads,
    this._accountKey, {
    this.leaveRunning = false,
  });

  /// For a run nobody asked for: an item the system is sending is left to it, so that leaving
  /// the app never leaves less going than before. An unreadable journal leaves every item.
  final bool leaveRunning;

  final ResumableUploader _inner;
  final NativeUploads _uploads;
  final String _accountKey;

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
    if (leaveRunning && await _systemSends(itemKey)) {
      return const UploadFailed(UploadFailureKind.handedOver);
    }
    if (!await _quiet(itemKey)) {
      return const UploadFailed(UploadFailureKind.busy);
    }
    return _inner.upload(
      itemKey: itemKey,
      blake3: blake3,
      size: size,
      source: source,
      cancel: cancel,
      presence: presence,
      onProgress: onProgress,
    );
  }

  @override
  Future<PresenceResult> checkPresence(
    Iterable<String> blake3, {
    Future<void>? cancel,
  }) => _inner.checkPresence(blake3, cancel: cancel);

  Future<bool> _systemSends(String itemKey) async {
    try {
      return (await _uploads.list(_accountKey))
          .any((chunk) => chunk.itemKey == itemKey && chunk.running);
    } on Object {
      return true;
    }
  }

  Future<bool> _quiet(String itemKey) async {
    final List<NativeChunk> mine;
    try {
      mine = [
        for (final chunk in await _uploads.list(_accountKey))
          if (chunk.itemKey == itemKey) chunk,
      ];
    } on Object {
      // The journal cannot be read: the one case in which the run goes on.
      return true;
    }
    if (mine.isEmpty) return true;
    try {
      if (mine.any((c) => c.running) &&
          !await _uploads.quiesce(_accountKey, itemKey)) {
        return false;
      }
    } on Object {
      // A task that cannot be told to stop may still run: the item waits.
      return false;
    }
    var quiet = true;
    for (final chunk in mine) {
      try {
        // Refused when a task runs now (started after the list): the item waits.
        if (!await _uploads.acknowledge(chunk)) quiet = false;
      } on Object {
        // One that fails does not keep the others from being tried; a finished chunk that stays
        // is dealt with by the next reconcile.
      }
    }
    return quiet;
  }
}
