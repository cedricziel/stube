import 'dart:async';
import 'dart:convert';
import 'dart:math';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'abort.dart';
import 'exchange.dart';
import 'failure.dart';
import 'presence.dart';
import 'session.dart';
import 'state_store.dart';
import 'timeouts.dart';
import 'upload_source.dart';
import 'wire.dart';
import 'within.dart';

/// The upload draft's interop version the server implements.
const _interopVersion = '11';

/// The chunk size when the caller does not choose one: 8 MiB.
const defaultUploadChunkBytes = 8 * 1024 * 1024;

/// One append the uploader is about to send, offered to a [ChunkHandoff] instead.
final class ChunkHandoffRequest {
  /// Describes the append of [length] bytes at [offset] of the upload at [path] for [itemKey];
  /// [last] is true when it ends the content, and [source] holds the bytes.
  const ChunkHandoffRequest({
    required this.itemKey,
    required this.path,
    required this.offset,
    required this.length,
    required this.last,
    required this.source,
  });

  /// The item the upload belongs to.
  final String itemKey;

  /// The server path of the upload (the one saved in the store).
  final String path;

  /// The upload offset of the first byte: what the server reported (`HEAD`, or the answer to
  /// the creation).
  final int offset;

  /// The number of bytes of this append.
  final int length;

  /// Whether it is the last append (`Upload-Complete: ?1`).
  final bool last;

  /// The bytes of the whole content; this append is `source.open(offset, length)`.
  final UploadSource source;
}

/// Takes over the sending of an append, for a transport that outlives the call (the phone's
/// background session): it receives the append the uploader would send and the call ends with
/// the failure it returns. Presence, creation, `HEAD`, the saved state and the token stay the
/// uploader's own; only the PATCH is somebody else's.
///
/// Return [UploadFailureKind.handedOver] when the transport took the append: the call ends
/// without a result for it and nothing is cleared. Return [UploadFailureKind.busy] for "another
/// writer has this upload now, ask again later": the caller treats that as waiting. Any other
/// failure is reported as it is. A handoff is never retried inside the call, and a throw of
/// it ends the call as `busy`: nothing it did is believed to have been sent.
typedef ChunkHandoff = Future<UploadFailure> Function(
  ChunkHandoffRequest chunk,
);

/// An upload over [StubeClient.send]: check first, create, append in chunks.
///
/// [upload] checks first and sends nothing when the server holds the content. Otherwise it
/// continues the upload saved in the store, or creates one, and appends [chunkBytes] at a
/// time, verifying every answer. The creation is re-sent only with the key saved before it;
/// a saved upload is continued only from the offset an authenticated `HEAD` reports; saved
/// state for other content or with a path that is not the server's upload route is
/// discarded, and the upload starts again under a new key. A body is never replayed.
///
/// The presence check is sent once per call, unless the caller passes the answer of a batch
/// check ([checkPresence]) that covers the content. When the token is refused, the client has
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
///
/// Neither the store nor the session probe can hold a call: each is waited for at most its
/// deadline in [UploadTimeouts] and not past the caller's cancellation.
///
/// A call never writes or sends after it has a store write it cannot confirm. A clear or save
/// that fails, runs past its deadline or is given up on ends the call before any further write
/// or request ([UploadFailureKind.stateUnavailable], with `stateCleanupFailed` for a clear),
/// and once the caller's cancellation is seen no save or clear starts, apart from the clear
/// after the server confirmed completion, which nothing follows. A write that was given up on
/// may still land later, so the next call for the item settles it first, for at most the store
/// deadline, then loads fresh state and goes on with what it finds.
///
/// That tracking is per store instance within one isolate, kept on the store object. One call
/// per item at a time is the caller's responsibility: concurrent calls for the same item on
/// one store are not supported. A store shared with other isolates or processes (a native
/// background path, say) has to order its own writes: the uploader cannot see them.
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
  /// [timers] makes every timer the call waits on; a test passes its own to drive time by
  /// hand.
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
  ///
  /// Set [retryInterrupted] to false when resuming or restarting after a
  /// failure requires renewed consent. A later call can still use saved state.
  ResumableUploader({
    required this._client,
    required this._store,
    this._retryInterrupted = true,
    int chunkBytes = defaultUploadChunkBytes,
    String Function()? newIdempotencyKey,
    this._session,
    this._handoff,
    UploadTimeouts? timeouts,
    this._timers = Timer.new,
  }) : chunkBytes = _positive(chunkBytes),
       _timeouts = timeouts ?? UploadTimeouts(),
       _newKey = newIdempotencyKey ?? _randomKey;

  /// The most bytes one append carries, unless the server advertises a lower
  /// `max-append-size`; a `min-append-size` raises it, except for the last append.
  final int chunkBytes;

  final StubeClient _client;
  final UploadStateStore _store;
  final bool _retryInterrupted;
  final String Function() _newKey;
  final Future<UploadSession> Function()? _session;
  final UploadTimeouts _timeouts;
  final UploadTimerFactory _timers;
  final ChunkHandoff? _handoff;

  /// Uploads [size] bytes from [source] whose BLAKE3 is [blake3] (64 lowercase hex
  /// digits), remembering its progress under [itemKey].
  ///
  /// Expected outcomes are returned, as an [UploadCompleted], an [UploadAlreadyPresent]
  /// or an [UploadFailure]; a failure keeps what was saved.
  /// A hash or size out of range is [UploadFailureKind.invalidInput], before any request.
  ///
  /// [onProgress] hears every offset the server confirmed, as an upload moves forward and not
  /// more than once for an offset: the one a `HEAD` reports and the one after each append,
  /// the size at the end. It is not called for an upload the server already held. A throw of
  /// it is ignored.
  ///
  /// A [presence] answer that covers [blake3] stands in for the check, so no check is sent:
  /// a hash it holds ends the call as [UploadAlreadyPresent], one it does not goes on to
  /// the upload. How long such an answer can be trusted is the caller's decision; an answer
  /// that does not cover [blake3] is ignored.
  ///
  /// Completing [cancel] (normally) aborts the request in flight and returns
  /// [UploadFailureKind.cancelled] with the saved state kept. The one exception is an
  /// answer that reaches the call, within the abort grace, as a terminal success the
  /// server confirmed (the blob is present, the upload is complete): a cancel does not turn
  /// that into a failure, so it is returned as [UploadAlreadyPresent] or [UploadCompleted]
  /// with [UploadResult.stateCleanupFailed] set, as the clear after it is not started.
  /// Every other answer after the cancel, failures included and whichever way they are
  /// thrown, ends the call `cancelled` and starts no store write, no further request of
  /// the uploader's and no session probe.
  ///
  /// The caller's cancel does not reach into [StubeClient.send]: when a `401` is still on
  /// its way, `send` may go on to refresh the token, start a step-up, sign the account out
  /// or repeat a body-less request through the client's [AuthHandler], also after this
  /// call has returned `cancelled`. Those effects are the client's, unchanged by the
  /// cancel, and a late answer never changes the result. No exception, message or
  /// header value from the transport escapes: each is reported as a kind (an unauthenticated
  /// or step-up problem as [UploadFailureKind.authRetry], other problems as their status and
  /// type, connection and timeout errors as [UploadFailureKind.network]).
  Future<UploadResult> upload({
    required String itemKey,
    required String blake3,
    required int size,
    required UploadSource source,
    Future<void>? cancel,
    PresenceChecked? presence,
    void Function(int bytes)? onProgress,
  }) async {
    if (!isValidUploadInput(blake3, size)) {
      return const UploadFailed(UploadFailureKind.invalidInput);
    }
    final caller = CancelSignal(cancel);
    try {
      return await _run(
        itemKey,
        blake3,
        size,
        source,
        caller,
        presence,
        onProgress,
      );
    } on UploadStop catch (stop) {
      // What a retry could not use is forgotten: the upload is gone, the server stored
      // other content, or the server would never take this size.
      if (const {
        UploadFailureKind.uploadGone,
        UploadFailureKind.digestMismatch,
        UploadFailureKind.payloadTooLarge,
      }.contains(stop.failure.kind)) {
        if (!await _clear(itemKey, caller)) {
          return stop.failure.withStateCleanupFailed();
        }
      }
      if (stop.unauthenticated) return await _bySession(stop.failure, caller);
      return stop.failure;
    }
  }

  /// Asks in one request which of [blake3] (64 lowercase hex digits each) the server holds
  /// for the account, for up to [maxPresenceHashes] distinct hashes.
  ///
  /// Repeated hashes are asked once. More distinct hashes than that, or one that is not
  /// well formed, is [UploadFailureKind.invalidInput] before any request; nothing to ask
  /// sends nothing. The request is sent once, under the same deadline, abort and
  /// refused-token rules as the check inside [upload], and it needs no store. An answer
  /// that does not account for every hash asked, and only those, is a
  /// [UploadFailureKind.contractViolation].
  ///
  /// The answer is a snapshot of the account's own holdings: content another account holds
  /// reads as absent. It changes no state of the uploader.
  Future<PresenceResult> checkPresence(
    Iterable<String> blake3, {
    Future<void>? cancel,
  }) async {
    final hashes = {...blake3}.toList();
    if (hashes.length > maxPresenceHashes || !hashes.every(isValidBlake3Hex)) {
      return const PresenceFailed(UploadFailed(UploadFailureKind.invalidInput));
    }
    if (hashes.isEmpty) return PresenceChecked(present: {}, absent: {});
    final caller = CancelSignal(cancel);
    try {
      await Future<void>.microtask(() {});
      return await _checkMany(hashes, caller);
    } on UploadStop catch (stop) {
      return PresenceFailed(
        stop.unauthenticated
            ? await _bySession(stop.failure, caller)
            : stop.failure,
      );
    }
  }

  /// The failure for a refused token, once the session probe has said what is left.
  ///
  /// The probe is waited for at most [UploadTimeouts.probe] (then the account's state is
  /// unknown: [UploadFailureKind.sessionUnavailable]), and not past the caller's
  /// cancellation ([UploadFailureKind.cancelled]).
  Future<UploadFailure> _bySession(
    UploadFailure refused,
    CancelSignal cancel,
  ) async {
    final probe = _session;
    if (probe == null) return refused;
    if (cancel.fired) return const UploadFailed(UploadFailureKind.cancelled);
    final UploadSession session;
    try {
      session = await within(
        Future.sync(probe),
        _timeouts.probe,
        cancel,
        _timers,
      );
    } on WaitCancelled {
      return const UploadFailed(UploadFailureKind.cancelled);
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
    CancelSignal cancel,
    PresenceChecked? presence,
    void Function(int bytes)? onProgress,
  ) async {
    // Lets a cancellation that is already complete be seen before the first request.
    await Future<void>.microtask(() {});
    cancel.check();
    await _settleAbandoned(itemKey, cancel);
    // Nothing is sent before the store is known to work.
    var state = await _load(itemKey, cancel);
    final claimExpiresAt = presence != null && presence.covers(blake3)
        ? presence.present[blake3]
        : await _checkPresent(blake3, cancel);
    if (claimExpiresAt != null) {
      return UploadAlreadyPresent(
        claimExpiresAt,
        stateCleanupFailed: !await _clear(itemKey, cancel),
      );
    }
    if (state != null && !_reusable(state, blake3, size)) {
      // An unconfirmed clear may still land and erase what is saved next: stop instead.
      await _clearBeforeGoingOn(itemKey, cancel);
      state = null;
    }
    final call = _Call(
      itemKey,
      blake3,
      size,
      source,
      cancel,
      trustCreate: state == null,
      onProgress: onProgress,
    );
    call.state = state ?? await _begin(call);
    while (true) {
      try {
        return await _attempt(call);
      } on UploadStop catch (stop) {
        // The handoff's answer is final for this call: its caller decides what comes next.
        if (stop.fromHandoff) rethrow;
        final failure = stop.failure;
        final kind = failure.kind;
        if (_retryInterrupted &&
            kind == UploadFailureKind.uploadGone &&
            call.state.uploadPath != null &&
            !call.restarted) {
          // The upload is gone: forget it, then start over once under a new key. When it
          // cannot be forgotten the old key and path would come back, so stop instead.
          await _clearBeforeGoingOn(
            itemKey,
            cancel,
            cause: UploadFailureKind.uploadGone,
          );
          final UploadState fresh;
          try {
            fresh = await _begin(call);
          } on UploadStop catch (saving) {
            if (saving.failure.kind == UploadFailureKind.cancelled) rethrow;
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
        if (_retryInterrupted &&
            _recoverable.contains(kind) &&
            call.progress.failed()) {
          continue;
        }
        if (failure is UploadServerFailure &&
            !failure.retryable &&
            failure.status != 409 &&
            call.state.uploadPath == null) {
          // The server answered the creation with a failure it stored for this key.
          if (!await _clear(itemKey, cancel)) {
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
    await _save(call.itemKey, state, call.cancel);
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
        confirmsSuccess: (answer) => _confirms(() {
          if (parseUploadComplete(answer.headers['upload-complete']) != true) {
            return false;
          }
          verifyReplayedCompletion(answer, call.blake3, size);
          return true;
        }),
      );
      // A creation retried after the upload finished answers with its completion and
      // no limit, so it is verified as a completion before anything else.
      if (parseUploadComplete(answer.headers['upload-complete']) == true) {
        final completion = verifyReplayedCompletion(answer, call.blake3, size);
        call.report(size);
        return UploadCompleted(
          completion,
          stateCleanupFailed: !await _clear(call.itemKey, call.cancel),
        );
      }
      final path = verifyCreated(
        answer,
        size: size,
        trustOffset: call.trustCreate,
      );
      call.limits = verifyAppendSizes(answer);
      call.state = call.state.withUploadPath(path);
      await _save(call.itemKey, call.state, call.cancel);
      known = call.trustCreate;
    }
    final path = call.state.uploadPath!;
    if (!known) {
      final answer = await _send(cancel, 'HEAD', path);
      offset = verifyHead(answer, size);
      call.limits = verifyHeadLimits(answer, size) ?? call.limits;
    }
    call.progress.seen(offset);
    call.report(offset);
    while (true) {
      final length = min(_chunk(call.limits), size - offset);
      final last = offset + length == size;
      final handoff = _handoff;
      // An upload that holds every byte only needs its completion replayed: a request with no
      // body, which the transport that outlives the call has no use for.
      if (handoff != null && length > 0) {
        throw UploadStop(
          await _handedOff(handoff, call, path, offset, length, last),
          fromHandoff: true,
        );
      }
      call.progress.sent(offset + length);
      final response = await _append(
        cancel,
        path,
        call.source,
        offset,
        length,
        last,
        confirmsSuccess: last
            ? (answer) => _confirms(() {
                verifyCompleted(answer, call.blake3, size);
                return true;
              })
            : null,
      );
      if (last) {
        final completion = verifyCompleted(response, call.blake3, size);
        call.report(size);
        return UploadCompleted(
          completion,
          stateCleanupFailed: !await _clear(call.itemKey, call.cancel),
        );
      }
      offset = verifyAppended(response, offset + length);
      call.progress.seen(offset);
      call.report(offset);
    }
  }

  /// What the handoff says of the append it took, as the failure that ends the call. An error
  /// of it is `busy`: the append was not sent by this call, and nothing is cleared. A cancel
  /// before the offer sends nothing; a cancel while the handoff works ends the call as
  /// `cancelled` without waiting for it, and the chunk it was cutting may still reach the
  /// transport, so the next call finds it there instead of sending the bytes again.
  Future<UploadFailure> _handedOff(
    ChunkHandoff handoff,
    _Call call,
    String path,
    int offset,
    int length,
    bool last,
  ) {
    if (call.cancel.fired) {
      return Future.value(const UploadFailed(UploadFailureKind.cancelled));
    }
    final answer = Completer<UploadFailure>();
    final unlisten = call.cancel.listen(() {
      if (!answer.isCompleted) {
        answer.complete(const UploadFailed(UploadFailureKind.cancelled));
      }
    });
    Future.sync(
      () => handoff(
        ChunkHandoffRequest(
          itemKey: call.itemKey,
          path: path,
          offset: offset,
          length: length,
          last: last,
          source: call.source,
        ),
      ),
    ).then(
      (failure) {
        if (!answer.isCompleted) answer.complete(failure);
      },
      onError: (Object _) {
        if (!answer.isCompleted) {
          answer.complete(const UploadFailed(UploadFailureKind.busy));
        }
      },
    );
    return answer.future.whenComplete(unlisten);
  }

  /// The saved state, or a stop when the store cannot say: it errs, does not answer within
  /// [UploadTimeouts.store] ([UploadFailureKind.stateUnavailable]) or the caller cancels
  /// first ([UploadFailureKind.cancelled]). Its error is not kept.
  Future<UploadState?> _load(String itemKey, CancelSignal cancel) async {
    try {
      return await within(
        Future.sync(() => _store.load(itemKey)),
        _timeouts.store,
        cancel,
        _timers,
      );
    } on WaitCancelled {
      throw const UploadStop(UploadFailed(UploadFailureKind.cancelled));
    } on Object {
      throw const UploadStop(UploadFailed(UploadFailureKind.stateUnavailable));
    }
  }

  /// Saves [state], or stops before the request it guards when the store cannot, as
  /// [_load] does.
  ///
  /// A save that is given up on may still land later. It is remembered, and the next call
  /// for the item waits for it before touching the store ([_settleAbandoned]), so that it
  /// cannot overwrite what that call writes.
  Future<void> _save(
    String itemKey,
    UploadState state,
    CancelSignal cancel,
  ) async {
    // Once the caller's cancellation is seen nothing new is written.
    cancel.check();
    final work = Future.sync(() => _store.save(itemKey, state));
    try {
      await within(work, _timeouts.store, cancel, _timers);
    } on WaitCancelled {
      _abandon(itemKey, work);
      throw const UploadStop(UploadFailed(UploadFailureKind.cancelled));
    } on WaitTimedOut {
      _abandon(itemKey, work);
      throw const UploadStop(UploadFailed(UploadFailureKind.stateUnavailable));
    } on Object {
      throw const UploadStop(UploadFailed(UploadFailureKind.stateUnavailable));
    }
  }

  /// Clears the saved state; whether the store managed to within [UploadTimeouts.store] and
  /// before the caller cancelled. Its error is not kept. A clear that was given up on is
  /// remembered like a save.
  Future<bool> _clear(String itemKey, CancelSignal cancel) async {
    // Not started once the caller's cancellation is seen: it counts as unconfirmed.
    if (cancel.fired) return false;
    final work = Future.sync(() => _store.clear(itemKey));
    try {
      await within(work, _timeouts.store, cancel, _timers);
      return true;
    } on WaitTimedOut {
      _abandon(itemKey, work);
      return false;
    } on WaitCancelled {
      _abandon(itemKey, work);
      return false;
    } on Object {
      return false;
    }
  }

  /// Clears the saved state before the call goes on, or stops the call.
  ///
  /// A clear that failed, ran past its deadline or was given up on may still land, and
  /// would then erase what the call saves next, after a request used it. So the call writes
  /// and sends nothing more: [UploadFailureKind.stateUnavailable] (or `cancelled`), with
  /// `stateCleanupFailed` and the saved state as it was.
  Future<void> _clearBeforeGoingOn(
    String itemKey,
    CancelSignal cancel, {
    UploadFailureKind? cause,
  }) async {
    cancel.check();
    final cleared = await _clear(itemKey, cancel);
    if (!cleared) {
      throw UploadStop(
        UploadFailed(
          cancel.fired
              ? UploadFailureKind.cancelled
              : UploadFailureKind.stateUnavailable,
          cause: cancel.fired ? null : cause,
          stateCleanupFailed: true,
        ),
      );
    }
    cancel.check();
  }

  /// The writes given up on, by store: every uploader over the same store sees them.
  static final _abandonedBy = Expando<Map<String, Set<Future<void>>>>();

  Map<String, Set<Future<void>>> get _abandoned => _abandonedBy[_store] ??= {};

  void _abandon(String itemKey, Future<void> work) {
    final settled = work.then<void>((_) {}, onError: (Object _) {});
    final pending = _abandoned.putIfAbsent(itemKey, () => {})..add(settled);
    unawaited(
      settled.whenComplete(() {
        pending.remove(settled);
        if (pending.isEmpty && identical(_abandoned[itemKey], pending)) {
          _abandoned.remove(itemKey);
        }
      }),
    );
  }

  /// Waits for the writes of an earlier call for [itemKey] that were given up on, so that
  /// none of them can land after this call's own. When one is still pending after
  /// [UploadTimeouts.store], nothing is sent ([UploadFailureKind.stateUnavailable]).
  Future<void> _settleAbandoned(String itemKey, CancelSignal cancel) async {
    final pending = _abandoned[itemKey];
    if (pending == null || pending.isEmpty) return;
    try {
      await within(
        Future.wait(pending.toList()),
        _timeouts.store,
        cancel,
        _timers,
      );
    } on WaitCancelled {
      throw const UploadStop(UploadFailed(UploadFailureKind.cancelled));
    } on Object {
      throw const UploadStop(UploadFailed(UploadFailureKind.stateUnavailable));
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
  Future<DateTime?> _checkPresent(String blake3, CancelSignal cancel) async {
    final response = await _postCheck(
      [blake3],
      cancel,
      (answer) => _presentIn(answer, blake3) != null,
    );
    return _presentIn(response, blake3);
  }

  Future<PresenceChecked> _checkMany(
    List<String> hashes,
    CancelSignal cancel,
  ) async => _presenceIn(
    await _postCheck(hashes, cancel, (answer) {
      _presenceIn(answer, hashes);
      return true;
    }),
    hashes,
  );

  Future<http.Response> _postCheck(
    List<String> hashes,
    CancelSignal cancel,
    bool Function(http.Response answer) confirms,
  ) async {
    cancel.check();
    final payload = utf8.encode(
      jsonEncode(BlobCheckRequest(hashes: hashes).toJson()),
    );
    final abort = _abortFor(cancel, _timeouts.request);
    return callUpload(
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
      confirmsSuccess: (answer) => _confirms(() => confirms(answer)),
    );
  }

  static BlobCheckResponse _decodeCheck(http.Response response) {
    if (response.statusCode != 200) refuseAnswer(response);
    try {
      return BlobCheckResponse.fromJson(
        jsonDecode(utf8.decode(response.bodyBytes)) as Map<String, dynamic>,
      );
    } on Object {
      throw violation;
    }
  }

  static DateTime? _presentIn(http.Response response, String blake3) {
    for (final present in _decodeCheck(response).present) {
      if (present.blake3 == blake3) return present.expiresAt;
    }
    return null;
  }

  /// The answer for [asked], which must account for each of them once and for nothing else.
  static PresenceChecked _presenceIn(
    http.Response response,
    List<String> asked,
  ) {
    final answer = _decodeCheck(response);
    final present = <String, DateTime>{};
    final absent = <String>{};
    for (final held in answer.present) {
      if (present.containsKey(held.blake3)) throw violation;
      present[held.blake3] = held.expiresAt;
    }
    for (final hash in answer.absent) {
      if (!absent.add(hash)) throw violation;
    }
    final all = {...present.keys, ...absent};
    if (all.length != present.length + absent.length ||
        all.length != asked.length ||
        !all.containsAll(asked)) {
      throw violation;
    }
    return PresenceChecked(present: present, absent: absent);
  }

  /// The size of the next append: [chunkBytes], capped at the server's `max-append-size`
  /// and raised to its `min-append-size`. Only the last append may be smaller.
  int _chunk(({int? min, int? max}) limits) =>
      max(min(chunkBytes, limits.max ?? chunkBytes), limits.min ?? 1);

  Future<http.Response> _append(
    CancelSignal cancel,
    String path,
    UploadSource source,
    int offset,
    int length,
    bool last, {
    bool Function(http.Response answer)? confirmsSuccess,
  }) {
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
      confirmsSuccess: confirmsSuccess,
    );
  }

  Future<http.Response> _send(
    CancelSignal cancel,
    String method,
    String path, {
    Map<String, String> headers = const {},
    Stream<List<int>>? body,
    int? contentLength,
    SourceGuard? guard,
    bool Function(http.Response answer)? confirmsSuccess,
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
      confirmsSuccess: confirmsSuccess ?? (_) => false,
    );
  }

  /// Whether [verify] accepts an answer.
  static bool _confirms(bool Function() verify) {
    try {
      return verify();
    } on Object {
      return false;
    }
  }

  RequestAbort _abortFor(
    CancelSignal cancel,
    Duration deadline, {
    Duration? noProgress,
  }) => RequestAbort(
    cancel: cancel,
    deadline: deadline,
    grace: _timeouts.abortGrace,
    noProgress: noProgress,
    timers: _timers,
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
    this.onProgress,
  });

  final String itemKey;
  final String blake3;
  final int size;
  final UploadSource source;
  final CancelSignal cancel;

  /// Whether a creation may be believed to start at offset 0: not when the key was
  /// saved by an earlier call, whose creation may have been appended to.
  bool trustCreate;
  late UploadState state;
  var limits = (min: null as int?, max: null as int?);
  var restarted = false;
  final progress = _Progress();

  final void Function(int bytes)? onProgress;
  var _reported = 0;

  /// Tells the caller [offset] when the server has confirmed more than it was told. What the
  /// callback does, a throw included, never reaches the upload.
  void report(int offset) {
    if (offset <= _reported) return;
    _reported = offset;
    try {
      onProgress?.call(offset);
    } on Object {
      // A screen that is gone must not fail an upload.
    }
  }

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

/// Stops the call before a request when the caller already cancelled.
extension on CancelSignal {
  void check() {
    if (fired) {
      throw const UploadStop(UploadFailed(UploadFailureKind.cancelled));
    }
  }
}
