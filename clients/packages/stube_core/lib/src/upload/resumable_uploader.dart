import 'dart:math';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'exchange.dart';
import 'failure.dart';
import 'state_store.dart';
import 'upload_source.dart';
import 'wire.dart';

/// The upload draft's interop version the server implements.
const _interopVersion = '11';

/// The chunk size when the caller does not choose one: 8 MiB.
const defaultUploadChunkBytes = 8 * 1024 * 1024;

/// An upload over [StubeClient.send]: check first, create, append in chunks.
///
/// [upload] checks first and sends nothing when the server holds the content. Otherwise it
/// continues the upload saved in the store, or creates one, and appends [chunkBytes] at a
/// time, verifying every answer. The creation is re-sent only with the key saved before it;
/// a saved upload is continued only from the offset an authenticated `HEAD` reports; saved
/// state for other content or with a path that is not the server's upload route is
/// discarded, and the upload starts again under a new key. A body is never replayed. A
/// failure is returned with the saved key and path kept; recovering from one inside a call
/// is the job of the layers that follow.
class ResumableUploader {
  /// An uploader over [client] that keeps its progress in the store.
  ///
  /// Throws [ArgumentError] when [chunkBytes] is not positive, before any request.
  ///
  /// [newIdempotencyKey] makes the creation key; the default is 128 random bits.
  ResumableUploader({
    required StubeClient client,
    required this._store,
    int chunkBytes = defaultUploadChunkBytes,
    String Function()? newIdempotencyKey,
  }) : chunkBytes = _positive(chunkBytes),
       _client = client,
       _core = CoreApi(client),
       _newKey = newIdempotencyKey ?? _randomKey;

  /// The most bytes one append carries, unless the server advertises a lower
  /// `max-append-size`; a `min-append-size` raises it, except for the last append.
  final int chunkBytes;

  final StubeClient _client;
  final CoreApi _core;
  final UploadStateStore _store;
  final String Function() _newKey;

  /// Uploads [size] bytes from [source] whose BLAKE3 is [blake3] (64 lowercase hex
  /// digits), remembering its progress under [itemKey].
  ///
  /// Expected outcomes are returned, as an [UploadCompleted], an [UploadAlreadyPresent]
  /// or an [UploadFailure]; a failure keeps what was saved.
  /// A hash or size out of range is [UploadFailureKind.invalidInput], before any request.
  ///
  /// Completing [cancel] (normally) aborts the request in flight and returns
  /// [UploadFailureKind.cancelled] with the saved state kept. No exception, message or
  /// header value from the transport escapes: each is reported as a kind (an unauthenticated
  /// or step-up problem as [UploadFailureKind.authRetry], other problems as their status and
  /// type, connection and timeout errors as [UploadFailureKind.network]).
  Future<UploadResult> upload({
    required String itemKey,
    required String blake3,
    required int size,
    required UploadSource source,
    Future<void>? cancel,
  }) async {
    if (!isValidUploadInput(blake3, size)) {
      return const UploadFailed(UploadFailureKind.invalidInput);
    }
    try {
      return await _run(itemKey, blake3, size, source, _Cancel(cancel));
    } on UploadStop catch (stop) {
      // What a retry could not use is forgotten: the upload is gone, the server stored
      // other content, or the server would never take this size.
      if (const {
        UploadFailureKind.uploadGone,
        UploadFailureKind.digestMismatch,
        UploadFailureKind.payloadTooLarge,
      }.contains(stop.failure.kind)) {
        await _store.clear(itemKey);
      }
      return stop.failure;
    }
  }

  Future<UploadResult> _run(
    String itemKey,
    String blake3,
    int size,
    UploadSource source,
    _Cancel cancel,
  ) async {
    // Lets a cancellation that is already complete be seen before the first request.
    await Future<void>.microtask(() {});
    cancel.check();
    final claimExpiresAt = await _checkPresent(blake3);
    if (claimExpiresAt != null) {
      await _store.clear(itemKey);
      return UploadAlreadyPresent(claimExpiresAt);
    }
    var state = await _store.load(itemKey);
    if (state != null && !_reusable(state, blake3, size)) {
      await _store.clear(itemKey);
      state = null;
    }
    final resumed = state != null;
    if (state == null) {
      state = UploadState(
        blake3: blake3,
        size: size,
        idempotencyKey: _newKey(),
      );
      await _store.save(itemKey, state);
    }
    var path = state.uploadPath;
    var limits = (min: null as int?, max: null as int?);
    if (path == null) {
      final answer = await _send(
        cancel,
        'POST',
        '/api/v1/uploads',
        headers: {
          'upload-length': '$size',
          'stube-blake3': blake3,
          'idempotency-key': state.idempotencyKey,
        },
      );
      // A creation retried after the upload finished answers with its completion and
      // no limit, so it is verified as a completion before anything else.
      if (parseUploadComplete(answer.headers['upload-complete']) == true) {
        final completion = verifyReplayedCompletion(answer, blake3, size);
        await _store.clear(itemKey);
        return UploadCompleted(completion);
      }
      path = verifyCreated(answer, size: size, trustOffset: !resumed);
      limits = verifyAppendSizes(answer);
      await _store.save(itemKey, state.withUploadPath(path));
    }
    var offset = 0;
    if (resumed) {
      final answer = await _send(cancel, 'HEAD', path);
      offset = verifyHead(answer, size);
      limits = verifyAppendSizes(answer);
    }
    while (true) {
      final length = min(_chunk(limits), size - offset);
      final last = offset + length == size;
      final response = await _append(
        cancel,
        path,
        source,
        offset,
        length,
        last,
      );
      if (last) {
        final completion = verifyCompleted(response, blake3, size);
        await _store.clear(itemKey);
        return UploadCompleted(completion);
      }
      offset = verifyAppended(response, offset + length);
    }
  }

  /// Whether saved [state] is for this content and, when it has a path, that is a real
  /// upload route; anything else is discarded rather than sent to.
  bool _reusable(UploadState state, String blake3, int size) =>
      state.blake3 == blake3 &&
      state.size == size &&
      (state.uploadPath == null || isUploadRoute(state.uploadPath!));

  Future<DateTime?> _checkPresent(String blake3) async {
    final answer = await callUpload(
      () => _core.checkBlobs(body: BlobCheckRequest(hashes: [blake3])),
    );
    for (final present in answer.present) {
      if (present.blake3 == blake3) return present.expiresAt;
    }
    return null;
  }

  /// The size of the next append: [chunkBytes], capped at the server's `max-append-size`
  /// and raised to its `min-append-size`. Only the last append may be smaller.
  int _chunk(({int? min, int? max}) limits) =>
      max(min(chunkBytes, limits.max ?? chunkBytes), limits.min ?? 1);

  Future<http.Response> _append(
    _Cancel cancel,
    String path,
    UploadSource source,
    int offset,
    int length,
    bool last,
  ) {
    final guard = SourceGuard();
    return _send(
      cancel,
      'PATCH',
      path,
      headers: {
        'content-type': 'application/partial-upload',
        'upload-offset': '$offset',
        'upload-complete': last ? '?1' : '?0',
      },
      body: guard.bind(source, offset, length),
      contentLength: length,
      guard: guard,
    );
  }

  Future<http.Response> _send(
    _Cancel cancel,
    String method,
    String path, {
    Map<String, String> headers = const {},
    Stream<List<int>>? body,
    int? contentLength,
    SourceGuard? guard,
  }) {
    cancel.check();
    return callUpload(
      () => _client.send(
        method,
        path,
        headers: {'upload-draft-interop-version': _interopVersion, ...headers},
        body: body,
        contentLength: contentLength,
        abortTrigger: cancel.trigger,
      ),
      guard: guard,
      cancelled: () => cancel.fired,
    );
  }

  static int _positive(int chunkBytes) => chunkBytes > 0
      ? chunkBytes
      : throw ArgumentError.value(
          chunkBytes,
          'chunkBytes',
          'a chunk has at least one byte',
        );

  static String _randomKey() {
    final random = Random.secure();
    return [
      for (var i = 0; i < 16; i++)
        random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ].join();
  }
}

/// The caller's cancellation for one call.
final class _Cancel {
  _Cancel(Future<void>? future) {
    future?.then((_) => fired = true, onError: (Object _) => fired = true);
    trigger = future?.then((_) {}, onError: (Object _) {});
  }

  /// Completes normally when the caller cancels, which is what an abort trigger needs.
  late final Future<void>? trigger;

  /// Whether the caller cancelled.
  bool fired = false;

  /// Stops the call before a request when the caller already cancelled.
  void check() {
    if (fired) {
      throw const UploadStop(UploadFailed(UploadFailureKind.cancelled));
    }
  }
}
