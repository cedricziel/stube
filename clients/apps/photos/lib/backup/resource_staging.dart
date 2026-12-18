import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:stube_core/hashing.dart';
import 'package:stube_core/upload.dart';

/// Free space the phone keeps for itself while a resource is copied (mobile-apps D6, risks:
/// "skipped when free space is below 2× the file size plus 1 GiB").
const stagingReserveBytes = 1 << 30;

/// How often, in bytes copied, the free space is looked at again while copying.
const stagingRecheckEvery = 16 << 20;

/// The free space a copy of [size] bytes needs: the copy itself, the same again for what the
/// platform and the upload hold at the same time, and the phone's reserve.
int stagingSpaceNeeded(int size) => 2 * size + stagingReserveBytes;

/// A resource copied into a temporary file and hashed on the way (mobile-apps D6, step 2).
///
/// The file is the one the upload reads from, so the platform's original is read once. Call
/// [discard] when the resource is done or the run gives up on it (step 6).
final class StagedResource {
  StagedResource._(this.file, this.blake3, this.size);

  /// The copy, in the staging directory.
  final File file;

  /// The BLAKE3 of the bytes in [file], 64 lowercase hexadecimal characters.
  final String blake3;

  /// The number of bytes in [file].
  final int size;

  /// The copy as the source of an upload: the uploader opens it per request and resumes from
  /// any offset, so a retry or a resume reads the file again, never the original.
  UploadSource asUploadSource() => _FileUploadSource(file);

  /// Deletes the copy. Calling it again does nothing.
  Future<void> discard() async {
    try {
      await file.delete();
    } on PathNotFoundException {
      // Already gone.
    }
  }
}

final class _FileUploadSource implements UploadSource {
  const _FileUploadSource(this._file);

  final File _file;

  @override
  Stream<List<int>> open(int offset, int length) => length == 0
      ? const Stream.empty()
      : _file.openRead(offset, offset + length);
}

/// How a staging ended without an error.
sealed class StageResult {
  const StageResult();
}

/// The resource is in a temporary file with its hash.
final class Staged extends StageResult {
  /// A finished copy.
  const Staged(this.resource);

  /// The copy.
  final StagedResource resource;
}

/// There is not enough free space, so the item waits ("Not enough space on this phone").
/// Nothing is left behind; the platform's bytes are not read (or are no longer read).
final class NotEnoughSpace extends StageResult {
  /// Free space fell short of [needed].
  const NotEnoughSpace({required this.needed, required this.free});

  /// The free space this copy asked for.
  final int needed;

  /// The free space the phone reported.
  final int free;
}

/// The caller cancelled; the copy is removed and the platform's stream is cancelled.
final class StageCancelled extends StageResult {
  /// A cancelled staging.
  const StageCancelled();
}

/// The resource did not have the size the platform declared for it, so it changed (or was
/// not read completely). Carries no name or path.
final class StagingSourceChanged implements Exception {
  /// The resource's byte count differs from the declared one.
  const StagingSourceChanged();

  @override
  String toString() => 'StagingSourceChanged';
}

/// Copies the bytes [open] returns into a new file in [directory] while hashing them with
/// BLAKE3, one pass.
///
/// Before [open] is called, [freeBytes] must report [stagingSpaceNeeded] of [expectedSize], or
/// at least [stagingReserveBytes] when the size is unknown; otherwise the result is
/// [NotEnoughSpace] and nothing was read. While copying, free space is checked again every
/// [stagingRecheckEvery] bytes against the reserve. Completing [cancel] stops the copy at the
/// next chunk (or while waiting for one). Whatever ends the copy short of a [Staged] result,
/// including an error from the source, removes the file; errors are rethrown.
///
/// A resource whose length differs from [expectedSize] throws [StagingSourceChanged]. The
/// source is only read: its bytes are never modified. Hashing runs on the calling isolate, so
/// the caller runs this in a background isolate or task.
Future<StageResult> stageResource({
  required Stream<List<int>> Function() open,
  required Directory directory,
  required Future<int> Function() freeBytes,
  int? expectedSize,
  Future<void>? cancel,
}) async {
  final needed = expectedSize == null
      ? stagingReserveBytes
      : stagingSpaceNeeded(expectedSize);
  final free = await freeBytes();
  if (free < needed) {
    return NotEnoughSpace(needed: needed, free: free);
  }

  var cancelled = false;
  final cancelSignal = Completer<void>();
  if (cancel != null) {
    unawaited(
      cancel.then((_) {
        cancelled = true;
        if (!cancelSignal.isCompleted) cancelSignal.complete();
      }),
    );
  }
  // A cancel that is already complete is seen only after a turn of the event loop.
  await Future<void>.delayed(Duration.zero);
  if (cancelled) {
    return const StageCancelled();
  }

  await directory.create(recursive: true);
  final file = File('${directory.path}/${_name()}.part');
  final sink = file.openWrite();
  final hasher = Blake3Hasher();
  var written = 0;
  var sinceCheck = 0;
  var done = false;
  final chunks = StreamIterator(open());
  try {
    while (true) {
      final more = await Future.any<bool?>([
        chunks.moveNext(),
        cancelSignal.future.then((_) => null),
      ]);
      if (more == null) {
        return const StageCancelled();
      }
      if (!more) {
        break;
      }
      final chunk = chunks.current;
      if (cancelled) {
        return const StageCancelled();
      }
      written += chunk.length;
      if (expectedSize != null && written > expectedSize) {
        throw const StagingSourceChanged();
      }
      hasher.update(chunk);
      sink.add(chunk);
      sinceCheck += chunk.length;
      if (sinceCheck >= stagingRecheckEvery) {
        sinceCheck = 0;
        await sink.flush();
        final left = await freeBytes();
        if (left < stagingReserveBytes) {
          return NotEnoughSpace(needed: stagingReserveBytes, free: left);
        }
      }
    }
    if (expectedSize != null && written != expectedSize) {
      throw const StagingSourceChanged();
    }
    await sink.flush();
    await sink.close();
    done = true;
    return Staged(StagedResource._(file, hasher.finalizeHex(), written));
  } finally {
    if (!done) {
      await chunks.cancel();
      try {
        await sink.close();
      } on Object {
        // The write failed before; the file goes below.
      }
      try {
        await file.delete();
      } on PathNotFoundException {
        // Never created, or already gone.
      }
    }
  }
}

String _name() {
  final random = Random.secure();
  return [
    for (var i = 0; i < 8; i++)
      random.nextInt(256).toRadixString(16).padLeft(2, '0'),
  ].join();
}
