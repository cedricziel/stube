import 'dart:convert';
import 'dart:math';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'abort.dart';
import 'exchange.dart';
import 'failure.dart';
import 'session.dart';
import 'state_store.dart';
import 'timeouts.dart';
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
/// discarded, and the upload starts again under a new key. A body is never replayed.
///
/// The presence check is sent once per call. When the token is refused, the client has
/// refreshed it once (or could not) and never replays a body, so the call returns
/// [UploadFailureKind.authRetry] (or what the session probe makes of it), with the saved
/// state kept; the next call uses the refreshed token. After an access token expires, the
/// first call is therefore a retryable `authRetry`.
///
/// Inside one call a lost connection, a timeout or a mismatching offset is mended by asking
/// the server with `HEAD` where the upload is and resuming from that offset; the creation
/// is re-sent only under the same stored key. After three such rounds in a row that bring
/// the server's offset no further the failure is returned, retryable. An upload the server
/// no longer has (404 or 410) is started again once per call under a new key, once the old
/// state is cleared (when it cannot be, the call stops with
/// [UploadFailureKind.stateUnavailable]); a second gone in one call is returned. Any other
/// failure is returned with the saved key and path kept, except one the server would only
/// repeat (digest mismatch, a size over its limit, a stored creation failure), which clears
/// them.
///
/// The store is trusted with nothing: an error from it never escapes, and no request is
/// sent that its key or path was not saved for ([UploadFailureKind.stateUnavailable]).
class ResumableUploader {
  /// An uploader over [client] that keeps its progress in the store.
  ///
  /// Throws [ArgumentError] when [chunkBytes] is not positive, before any request.
  ///
  /// [newIdempotencyKey] makes the creation key; the default is 128 random bits.
  ///
  /// [timeouts] bound every request: one that runs past its deadline is aborted and ends as
  /// [UploadFailureKind.timedOut], which the call mends with a `HEAD` like any lost
  /// connection. Run the client on [uploadHttpClient], whose connect timeout bounds the
  /// phase an abort cannot reach.
  ///
  /// [session] tells whether the account is still signed in. It is asked once, and only
  /// when a call ends in a `401 unauthenticated` (the client has then refreshed or given
  /// up, and a body is never replayed): [UploadSession.alive] is
  /// [UploadFailureKind.authRetry], [UploadSession.signedOut]
  /// [UploadFailureKind.signInRequired], and [UploadSession.indeterminate], or a probe that
  /// throws or rejects, [UploadFailureKind.sessionUnavailable]. Without it every such
  /// refusal is [UploadFailureKind.authRetry]. No other failure asks it, and none clears
  /// the saved state. The app resets a known revocation when a new sign-in stores a token
  /// (see [uploadSessionFrom]).
  ResumableUploader({
    required this._client,
    required this._store,
    int chunkBytes = defaultUploadChunkBytes,
    String Function()? newIdempotencyKey,
    this._session,
    UploadTimeouts? timeouts,
  }) : chunkBytes = _positive(chunkBytes),
       _timeouts = timeouts ?? UploadTimeouts(),
       _newKey = newIdempotencyKey ?? _randomKey;

  /// The most bytes one append carries, unless the server advertises a lower
  /// `max-append-size`; a `min-append-size` raises it, except for the last append.
  final int chunkBytes;

  final StubeClient _client;
  final UploadStateStore _store;
  final String Function() _newKey;
  final Future<UploadSession> Function()? _session;
  final UploadTimeouts _timeouts;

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
        if (!await _clear(itemKey)) {
          return stop.failure.withStateCleanupFailed();
        }
      }
      if (stop.unauthenticated) return await _bySession(stop.failure);
      return stop.failure;
    }
  }

  /// The failure for a refused token, once the session probe has said what is left.
  Future<UploadFailure> _bySession(UploadFailure refused) async {
    final probe = _session;
    if (probe == null) return refused;
    final UploadSession session;
    try {
      session = await probe();
    } on Object {
      return const UploadFailed(UploadFailureKind.sessionUnavailable);
    }
    return switch (session) {
      UploadSession.alive => refused,
      UploadSession.signedOut => const UploadFailed(
        UploadFailureKind.signInRequired,
      ),
      UploadSession.indeterminate => const UploadFailed(
        UploadFailureKind.sessionUnavailable,
      ),
    };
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
    // Nothing is sent before the store is known to work.
    var state = await _load(itemKey);
    final claimExpiresAt = await _checkPresent(blake3, cancel);
    if (claimExpiresAt != null) {
      return UploadAlreadyPresent(
        claimExpiresAt,
        stateCleanupFailed: !await _clear(itemKey),
      );
    }
    if (state != null && !_reusable(state, blake3, size)) {
      // A failure to clear is harmless here: the new state replaces it, or is not made.
      await _clear(itemKey);
      state = null;
    }
    final call = _Call(
      itemKey,
      blake3,
      size,
      source,
      cancel,
      trustCreate: state == null,
    );
    call.state = state ?? await _begin(call);
    while (true) {
      try {
        return await _attempt(call);
      } on UploadStop catch (stop) {
        final failure = stop.failure;
        final kind = failure.kind;
        if (kind == UploadFailureKind.uploadGone &&
            call.state.uploadPath != null &&
            !call.restarted) {
          // The upload is gone: forget it, then start over once under a new key. When it
          // cannot be forgotten the old key and path would come back, so stop instead.
          if (!await _clear(itemKey)) {
            throw const UploadStop(
              UploadFailed(
                UploadFailureKind.stateUnavailable,
                cause: UploadFailureKind.uploadGone,
                stateCleanupFailed: true,
              ),
            );
          }
          final UploadState fresh;
          try {
            fresh = await _begin(call);
          } on UploadStop {
            // The old state is gone and the new key could not be saved: nothing is sent.
            throw const UploadStop(
              UploadFailed(
                UploadFailureKind.stateUnavailable,
                cause: UploadFailureKind.uploadGone,
              ),
            );
          }
          call.restart(fresh);
          continue;
        }
        if (_recoverable.contains(kind) && call.progress.failed()) continue;
        if (failure is UploadServerFailure &&
            !failure.retryable &&
            failure.status != 409 &&
            call.state.uploadPath == null) {
          // The server answered the creation with a failure it stored for this key.
          if (!await _clear(itemKey)) {
            throw UploadStop(failure.withStateCleanupFailed());
          }
        }
        rethrow;
      }
    }
  }

  /// Saves a state with a new key, so the key is stored before it is sent.
  Future<UploadState> _begin(_Call call) async {
    final state = UploadState(
      blake3: call.blake3,
      size: call.size,
      idempotencyKey: _newKey(),
    );
    await _save(call.itemKey, state);
    return state;
  }

  /// One pass: create when there is no upload yet, ask the server where it is, then
  /// append to the end. Every offset the server reports counts as progress.
  Future<UploadResult> _attempt(_Call call) async {
    final cancel = call.cancel;
    final size = call.size;
    var offset = 0;
    var known = false;
    if (call.state.uploadPath == null) {
      final answer = await _send(
        cancel,
        'POST',
        '/api/v1/uploads',
        headers: {
          'upload-length': '$size',
          'stube-blake3': call.blake3,
          'idempotency-key': call.state.idempotencyKey,
        },
      );
      // A creation retried after the upload finished answers with its completion and
      // no limit, so it is verified as a completion before anything else.
      if (parseUploadComplete(answer.headers['upload-complete']) == true) {
        final completion = verifyReplayedCompletion(answer, call.blake3, size);
        return UploadCompleted(
          completion,
          stateCleanupFailed: !await _clear(call.itemKey),
        );
      }
      final path = verifyCreated(
        answer,
        size: size,
        trustOffset: call.trustCreate,
      );
      call.limits = verifyAppendSizes(answer);
      call.state = call.state.withUploadPath(path);
      await _save(call.itemKey, call.state);
      known = call.trustCreate;
    }
    final path = call.state.uploadPath!;
    if (!known) {
      final answer = await _send(cancel, 'HEAD', path);
      offset = verifyHead(answer, size);
      call.limits = verifyHeadLimits(answer, size) ?? call.limits;
    }
    call.progress.seen(offset);
    while (true) {
      final length = min(_chunk(call.limits), size - offset);
      final last = offset + length == size;
      call.progress.sent(offset + length);
      final response = await _append(
        cancel,
        path,
        call.source,
        offset,
        length,
        last,
      );
      if (last) {
        final completion = verifyCompleted(response, call.blake3, size);
        return UploadCompleted(
          completion,
          stateCleanupFailed: !await _clear(call.itemKey),
        );
      }
      offset = verifyAppended(response, offset + length);
      call.progress.seen(offset);
    }
  }

  /// The saved state, or a stop when the store cannot say; its error is not kept.
  Future<UploadState?> _load(String itemKey) async {
    try {
      return await _store.load(itemKey);
    } on Object {
      throw const UploadStop(UploadFailed(UploadFailureKind.stateUnavailable));
    }
  }

  /// Saves [state], or stops before the request it guards when the store cannot.
  Future<void> _save(String itemKey, UploadState state) async {
    try {
      await _store.save(itemKey, state);
    } on Object {
      throw const UploadStop(UploadFailed(UploadFailureKind.stateUnavailable));
    }
  }

  /// Clears the saved state; whether the store managed to. Its error is not kept.
  Future<bool> _clear(String itemKey) async {
    try {
      await _store.clear(itemKey);
      return true;
    } on Object {
      return false;
    }
  }

  /// Whether saved [state] is for this content and, when it has a path, that is a real
  /// upload route; anything else is discarded rather than sent to.
  bool _reusable(UploadState state, String blake3, int size) =>
      state.blake3 == blake3 &&
      state.size == size &&
      (state.uploadPath == null || isUploadRoute(state.uploadPath!));

  /// Asks whether the server holds [blake3] already, once, under the same deadline and
  /// abort as every other request.
  ///
  /// The generated `checkBlobs` takes no abort trigger, so the check goes through
  /// [StubeClient.send] and its answer is decoded with the generated types. It is never sent
  /// again: `send` keeps its own rules for a refused token (one refresh, no replay of a
  /// body, a sign-out after a refusal that follows a refresh), and a `401` is the failure
  /// of the call, which the session probe then qualifies.
  Future<DateTime?> _checkPresent(String blake3, _Cancel cancel) async {
    cancel.check();
    final payload = utf8.encode(
      jsonEncode(BlobCheckRequest(hashes: [blake3]).toJson()),
    );
    final abort = _abortFor(cancel, _timeouts.request);
    final response = await callUpload(
      () => _client.send(
        'POST',
        '/api/v1/blobs/check',
        headers: const {
          'content-type': 'application/json',
          'accept': 'application/json',
        },
        body: Stream.value(payload),
        contentLength: payload.length,
        abortTrigger: abort.trigger,
      ),
      abort: abort,
    );
    return _presentIn(response, blake3);
  }

  static DateTime? _presentIn(http.Response response, String blake3) {
    if (response.statusCode != 200) refuseAnswer(response);
    final BlobCheckResponse answer;
    try {
      answer = BlobCheckResponse.fromJson(
        jsonDecode(utf8.decode(response.bodyBytes)) as Map<String, dynamic>,
      );
    } on Object {
      throw violation;
    }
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
    final abort = _abortFor(
      cancel,
      contentLength == null
          ? _timeouts.request
          : _timeouts.chunk(contentLength),
      noProgress: guard == null ? null : _timeouts.noProgress,
    );
    guard
      ?..onProgress = abort.touch
      ..onHandedOver = abort.bodyHandedOver;
    return callUpload(
      () => _client.send(
        method,
        path,
        headers: {'upload-draft-interop-version': _interopVersion, ...headers},
        body: body,
        contentLength: contentLength,
        abortTrigger: abort.trigger,
      ),
      guard: guard,
      abort: abort,
    );
  }

  RequestAbort _abortFor(
    _Cancel cancel,
    Duration deadline, {
    Duration? noProgress,
  }) => RequestAbort(
    cancel: cancel.trigger,
    deadline: deadline,
    grace: _timeouts.abortGrace,
    noProgress: noProgress,
  );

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

/// The failures a fresh look at the server can mend: the request did not get through, or
/// the offset it sent is not where the upload is.
const _recoverable = {
  UploadFailureKind.network,
  UploadFailureKind.timedOut,
  UploadFailureKind.offsetMismatch,
};

/// The most recoveries in a row that bring the server's offset no further.
const _maxRoundsWithoutProgress = 3;

/// What one [ResumableUploader.upload] call knows as it recovers.
final class _Call {
  _Call(
    this.itemKey,
    this.blake3,
    this.size,
    this.source,
    this.cancel, {
    required this.trustCreate,
  });

  final String itemKey;
  final String blake3;
  final int size;
  final UploadSource source;
  final _Cancel cancel;

  /// Whether a creation may be believed to start at offset 0: not when the key was
  /// saved by an earlier call, whose creation may have been appended to.
  bool trustCreate;
  late UploadState state;
  var limits = (min: null as int?, max: null as int?);
  var restarted = false;
  final progress = _Progress();

  /// Starts over under the new [fresh] state, once per call.
  void restart(UploadState fresh) {
    state = fresh;
    restarted = true;
    trustCreate = true;
    limits = (min: null, max: null);
    progress.reset();
  }
}

/// Counts recoveries that bring no new offset, so a dead server is not asked forever.
final class _Progress {
  var _best = -1;
  var _rounds = 0;
  int? _sentTo;

  /// Notes that an append up to [end] is about to be sent.
  void sent(int end) => _sentTo = max(_sentTo ?? 0, end);

  /// Notes an offset the server reported; a new furthest one ends the streak.
  ///
  /// What the server holds never goes back, and never passes what this call sent, so
  /// either is a contract violation.
  void seen(int offset) {
    if (offset < _best) throw violation;
    final sent = _sentTo;
    if (sent != null && offset > sent) throw violation;
    if (offset > _best) {
      _best = offset;
      _rounds = 0;
    }
  }

  /// Notes a recoverable failure; whether another round is allowed.
  bool failed() => ++_rounds <= _maxRoundsWithoutProgress;

  void reset() {
    _best = -1;
    _sentTo = null;
    _rounds = 0;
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
