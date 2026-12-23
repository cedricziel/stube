import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_upload_state_store.dart';
import 'package:photos/import/import_uploader.dart';
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';

/// What the next call of [FakeUploads.upload] does.
sealed class Behavior {
  const Behavior();
}

/// The server stores everything.
final class Complete extends Behavior {
  const Complete({this.cleanupFails = false});

  /// The saved state could not be cleared after the server confirmed.
  final bool cleanupFails;
}

/// The server already holds the content.
final class AlreadyThere extends Behavior {
  const AlreadyThere();
}

/// Some bytes are appended, then the process is killed (the answer is lost).
final class Killed extends Behavior {
  const Killed();
}

/// The call ends with [failure]; [clears] says whether the real uploader would
/// drop its saved state for it (a failure the server would only repeat).
final class Fails extends Behavior {
  const Fails(this.failure, {this.clears = false});

  final UploadFailure failure;
  final bool clears;
}

/// The server side of one upload.
final class ServerUpload {
  ServerUpload(this.path);

  final String path;
  int offset = 0;
}

/// A synthetic upload server and uploader in one: it keeps its progress in the
/// import queue's own state store, like the SDK's uploader, and creates one
/// server-side upload per idempotency key.
final class FakeUploads implements BlobUploads {
  FakeUploads(ImportQueue queue, {required this.onStored, Set<String>? shared})
    : _store = ImportUploadStateStore(queue);

  final ImportUploadStateStore _store;

  /// Called with the BLAKE3 when the server comes to hold the content.
  final void Function(String blake3) onStored;

  /// Server-side uploads by idempotency key; shared between restarts.
  final Map<String, ServerUpload> byKey = {};

  /// What the next calls do, in order. An empty script completes.
  final List<Behavior> script = [];

  /// Runs once, inside the next call, after the state was saved.
  Future<void> Function()? during;

  /// Per call: the key and path found saved, and the offset the server had.
  final List<({String? key, String? path, int offset})> calls = [];

  int _keys = 0;

  @override
  Future<UploadResult> upload({
    required String itemKey,
    required String blake3,
    required int size,
    required UploadSource source,
    Future<void>? cancel,
    void Function(int bytes)? onProgress,
  }) async {
    var state = await _store.load(itemKey);
    final found = state;
    if (state == null) {
      state = UploadState(
        blake3: blake3,
        size: size,
        idempotencyKey: 'up-${_keys++}-$itemKey',
      );
      await _store.save(itemKey, state);
    }
    final server = byKey.putIfAbsent(
      state.idempotencyKey,
      () => ServerUpload('/api/v1/uploads/${byKey.length}'),
    );
    if (state.uploadPath == null) {
      state = state.withUploadPath(server.path);
      await _store.save(itemKey, state);
    }
    calls.add((
      key: found?.idempotencyKey,
      path: found?.uploadPath,
      offset: server.offset,
    ));
    final during0 = during;
    during = null;
    if (during0 != null) await during0();
    final behavior = script.isEmpty ? const Complete() : script.removeAt(0);
    switch (behavior) {
      case Complete(:final cleanupFails):
        server.offset = size;
        onStored(blake3);
        if (!cleanupFails) await _store.clear(itemKey);
        return UploadCompleted(
          BlobUploadCompletion(
            blake3: blake3,
            claimExpiresAt: DateTime.utc(2026, 5, 1),
            sha256: 'sha',
            size: size,
            uploadId: 'u',
          ),
          stateCleanupFailed: cleanupFails,
        );
      case AlreadyThere():
        onStored(blake3);
        return UploadAlreadyPresent(DateTime.utc(2026, 5, 1));
      case Killed():
        server.offset += 4;
        return const UploadFailed(UploadFailureKind.network);
      case Fails(:final failure, :final clears):
        if (clears) await _store.clear(itemKey);
        return failure;
    }
  }
}

/// A source nobody reads: the fake uploader never opens it.
final class NoSources implements StagedUploadSources {
  const NoSources();

  @override
  UploadSource of(ImportItemRow item) => const _Nothing();
}

final class _Nothing implements UploadSource {
  const _Nothing();

  @override
  Stream<List<int>> open(int offset, int length) => const Stream.empty();
}
