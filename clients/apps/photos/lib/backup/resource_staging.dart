import 'dart:async';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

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

final Set<String> _writing = {};

/// Paths of the copies this isolate is writing right now, so a cleanup never removes one
/// under a running copy. A finished copy leaves the set: it belongs to whoever got it.
Set<String> get stagingCopiesInProgress => Set.unmodifiable(_writing);

/// A resource copied into a temporary file and hashed on the way (mobile-apps D6, step 2).
///
/// The file is the one the upload reads from, so the platform's original is read once. Call
/// [discard] when the resource is done or the run gives up on it (step 6).
final class StagedResource {
  StagedResource._(this.file, this.blake3, this.size);

  /// A copy that is already on disk, such as one found again after a restart. The caller
  /// vouches for [blake3] (it comes from the ledger's own row) and has checked that [file] has
  /// [size] bytes.
  factory StagedResource.existing(
    File file, {
    required String blake3,
    required int size,
  }) => StagedResource._(file, blake3, size);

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
/// [NotEnoughSpace] and nothing was read. That is the admission check. Copying then has its own
/// check, which does not keep the 2x figure: the bytes that may still be written are the free
/// space reported at the last probe less the reserve and what was written since, a chunk larger
/// than that is refused before it is written, and the figure is probed again every
/// [stagingRecheckEvery] bytes and once more after the last byte, before the copy is returned.
/// Another process can still use space after that probe. A [NotEnoughSpace] from a chunk
/// reports the reserve plus that chunk as `needed` and the space it was admitted against as
/// `free`, an estimate after earlier writes.
///
/// Completing [cancel] ends the copy at once, also while the first probe, the directory, the
/// source or a flush is pending; completing it with an error fails the copy with that error.
/// Whatever ends the copy short of a [Staged] result, including an error from the source, from
/// the file or from [open] itself, cancels the source without waiting for it, lets an active
/// flush settle, closes and deletes the file; errors are rethrown as they were.
///
/// The bytes hashed are the bytes written: each chunk is copied once and the copy goes to both,
/// so a source that reuses its buffer cannot make the file differ from its hash. A resource
/// whose length differs from [expectedSize] throws [StagingSourceChanged]. The source is only
/// read. Hashing runs on the calling isolate, so the caller runs this in a background isolate
/// or task. [openSink] replaces `File.openWrite` in tests.
Future<StageResult> stageResource({
  required Stream<List<int>> Function() open,
  required Directory directory,
  required Future<int> Function() freeBytes,
  int? expectedSize,
  Future<void>? cancel,
  IOSink Function(File file)? openSink,
}) async {
  final needed = expectedSize == null
      ? stagingReserveBytes
      : stagingSpaceNeeded(expectedSize);

  final finished = Completer<StageResult>();
  // An error nobody awaits any more (the copy is over) is not an uncaught one.
  finished.future.ignore();
  void finish(StageResult result) {
    if (!finished.isCompleted) finished.complete(result);
  }

  void fail(Object error, StackTrace stack) {
    if (!finished.isCompleted) finished.completeError(error, stack);
  }

  if (cancel != null) {
    unawaited(
      cancel.then((_) => finish(const StageCancelled()), onError: fail),
    );
  }

  final probe = freeBytes();
  final first = await Future.any<Object>([probe, finished.future]);
  if (first is StageResult) {
    // Cancelled while probing: the probe's own late answer or error is no one's now.
    unawaited(probe.then<void>((_) {}, onError: (Object _) {}));
    return first;
  }
  final free = first as int;
  if (free < needed) {
    return NotEnoughSpace(needed: needed, free: free);
  }
  // A cancel that is already complete is seen only after a turn of the event loop.
  await Future<void>.delayed(Duration.zero);
  if (finished.isCompleted) return finished.future;

  File? file;
  IOSink? sink;
  StreamSubscription<List<int>>? source;
  Future<void>? flushing;
  var kept = false;
  try {
    await directory.create(recursive: true);
    if (finished.isCompleted) return await finished.future;
    final copy = file = File('${directory.path}/${_name()}.part');
    _writing.add(copy.path);
    final out = sink = (openSink ?? (f) => f.openWrite())(copy);
    // Writes fail on the sink's own schedule, also while the source is stalled.
    unawaited(out.done.then<void>((_) {}, onError: fail));
    final hasher = Blake3Hasher();
    var written = 0;
    var sinceCheck = 0;
    var budget = free - stagingReserveBytes;

    Future<void> flush() => flushing = out.flush();

    Future<void> take(List<int> chunk) async {
      final next = written + chunk.length;
      if (expectedSize != null && next > expectedSize) {
        throw const StagingSourceChanged();
      }
      if (chunk.length > budget) {
        finish(
          NotEnoughSpace(
            needed: stagingReserveBytes + chunk.length,
            free: stagingReserveBytes + budget,
          ),
        );
        return;
      }
      // The source may reuse its buffer once it is resumed and the sink may keep what it
      // is given until the file takes it, so both get one copy that is no one else's.
      final bytes = Uint8List.fromList(chunk);
      hasher.update(bytes);
      out.add(bytes);
      written = next;
      budget -= chunk.length;
      sinceCheck += chunk.length;
      if (sinceCheck >= stagingRecheckEvery) {
        sinceCheck = 0;
        await flush();
        final left = await freeBytes();
        budget = left - stagingReserveBytes;
        if (budget < 0) {
          finish(NotEnoughSpace(needed: stagingReserveBytes, free: left));
        }
      }
    }

    // One subscription, paused while a chunk is taken, so the source is read no faster than
    // it is written and nothing accumulates per chunk.
    source = open().listen(null, cancelOnError: true);
    source
      ..onData((chunk) {
        if (finished.isCompleted) return;
        source?.pause();
        take(chunk).then((_) {
          if (!finished.isCompleted) source?.resume();
        }, onError: fail);
      })
      ..onError(fail)
      ..onDone(() async {
        if (finished.isCompleted) return;
        try {
          if (expectedSize != null && written != expectedSize) {
            throw const StagingSourceChanged();
          }
          await flush();
          if (finished.isCompleted) return;
          final left = await freeBytes();
          if (finished.isCompleted) return;
          if (left < stagingReserveBytes) {
            finish(NotEnoughSpace(needed: stagingReserveBytes, free: left));
            return;
          }
          await out.close();
          finish(Staged(StagedResource._(copy, hasher.finalizeHex(), written)));
        } on Object catch (error, stack) {
          fail(error, stack);
        }
      });

    final result = await finished.future;
    kept = result is Staged;
    return result;
  } finally {
    if (!kept) {
      // A source whose teardown never ends must not hold the copy on disk, and a sink
      // cannot be closed while a flush is pending.
      unawaited(_quietly(() => source?.cancel()));
      await _quietly(() => flushing);
      await _quietly(() => sink?.close());
      await _quietly(() => file?.delete());
    }
    if (file != null) _writing.remove(file.path);
  }
}

/// Runs [action] and ignores what it throws, so one cleanup step never skips the next or
/// replaces the failure that started the cleanup.
Future<void> _quietly(Future<void>? Function() action) async {
  try {
    await action();
  } on Object {
    // Cleanup only.
  }
}

String _name() {
  final random = Random.secure();
  return [
    for (var i = 0; i < 8; i++)
      random.nextInt(256).toRadixString(16).padLeft(2, '0'),
  ].join();
}
