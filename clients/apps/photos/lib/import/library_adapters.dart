import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart'
    show AccountSession, PhotosLookupClient, StubeProblem;
import 'package:stube_core/upload.dart';

import 'import_planner.dart';
import 'landing_files_adapter.dart' show LandingGuard;
import 'remote_access.dart';

/// The most hashes one lookup or blob check carries: the server refuses more
/// (`MAX_HASHES` in `stube-photos` `lookup.rs` and `stube-blobs` `check.rs`).
const importRequestHashLimit = 1000;

/// One request on the account's authenticated client: `StubeClient.send`, which
/// sends exactly once (no retry, no idempotency key), takes the abort trigger
/// and returns every status as a response (a `401` it throws as a
/// [StubeProblem] after it has tried to refresh the token).
typedef AuthenticatedSend = Future<http.Response> Function(
  String method,
  String path, {
  Map<String, String> headers,
  Stream<List<int>>? body,
  int? contentLength,
  Future<void>? abortTrigger,
});

final _hex64 = RegExp(r'^[0-9a-fA-F]{64}$');
final _assetId = RegExp(
  r'^stube:photos:asset:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$',
);

// The caller's hashes by the lowercase form the wire uses, in first-seen
// order. A hash that is not 64 hex digits is the caller's mistake: nothing is
// sent for any of them.
Map<String, List<String>> _byWireForm(List<String> hashes) {
  final byWire = <String, List<String>>{};
  for (final hash in hashes) {
    if (!_hex64.hasMatch(hash)) {
      throw const RemoteFailure(kind: RemoteFailureKind.invalidInput);
    }
    final given = byWire.putIfAbsent(hash.toLowerCase(), () => []);
    if (!given.contains(hash)) given.add(hash);
  }
  return byWire;
}

List<List<String>> _chunks(List<String> hashes) => [
  for (var i = 0; i < hashes.length; i += importRequestHashLimit)
    hashes.sublist(
      i,
      i + importRequestHashLimit > hashes.length
          ? hashes.length
          : i + importRequestHashLimit,
    ),
];

// The run's cancellation as the adapters see it. `fired` is set one microtask
// after the future completes, with a value or with an error, so a call waits
// one turn (`settle`) before it trusts it. [signal] is the same future with
// its error handled, safe to hand on.
final class _Cancelled {
  _Cancelled(Future<void>? source) {
    signal = source?.then<void>(
      (_) => fired = true,
      onError: (Object _) => fired = true,
    );
  }

  bool fired = false;
  Future<void>? signal;

  // A cancellation that was complete before the call is seen after this.
  static Future<void> settle() => Future<void>.microtask(() {});
}

/// [LibraryLookup] over `POST /api/photos/v1/assets/lookup`.
///
/// The wire (`stube-photos` `lookup.rs`): `{"blake3": [...]}` of at most 1000
/// hashes in any letter case, answered with a `found` object from each
/// lowercase hash to its global asset id (`stube:photos:asset:` and a UUID); a
/// hash without a match is simply absent from `found`, so a miss is only ever
/// read from a well-formed `200`. `403` is [RemoteAccessDenied] (no `library`
/// permission, or a share-link principal); everything else the caller cannot
/// use is a [RemoteFailure], never a miss.
///
/// The answers of several requests are merged, or none is given: half a
/// library answer would read as misses.
final class HttpLibraryLookup implements LibraryLookup {
  /// A lookup over [send], for the run that [isCurrent] and [cancel] belong to.
  ///
  /// [send] is the authenticated client of the account the run is for
  /// (`StubeClient.send`). The app library does not depend on `stube_api`, so
  /// this form serves tests; [HttpLibraryLookup.forSession] is how the app
  /// builds it.
  HttpLibraryLookup({
    required AuthenticatedSend send,
    required this.isCurrent,
    this.cancel,
    this.timeout = const Duration(seconds: 60),
  }) : _post = ((payload, abort) => send(
         'POST',
         _path,
         headers: _headers,
         body: Stream.value(payload),
         contentLength: payload.length,
         abortTrigger: abort,
       ));

  /// A lookup for [session], over [httpClient] under one guard that looks at
  /// [isCurrent] and [cancel] again just before each request is dispatched:
  /// the request is the session's own (its server, its token, none that is
  /// blank), so nothing else can carry it.
  factory HttpLibraryLookup.forSession(
    AccountSession session, {
    required http.Client httpClient,
    required bool Function() isCurrent,
    required Future<void> Function(AccountSession session)
    onAuthenticationFailure,
    Future<void>? cancel,
    Duration timeout = const Duration(seconds: 60),
  }) {
    final guard = LandingGuard(
      isCurrent: isCurrent,
      cancel: cancel,
      timeout: timeout,
    );
    final sender = PhotosLookupClient.forSession(
      session,
      httpClient: guard.wrap(httpClient),
      isCurrent: isCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
    );
    return HttpLibraryLookup._(
      (payload, abort) => sender.lookup(payload, abortTrigger: abort),
      isCurrent,
      cancel,
      timeout,
    );
  }

  HttpLibraryLookup._(this._post, this.isCurrent, this.cancel, this.timeout);

  final Future<http.Response> Function(List<int> payload, Future<void> abort)
  _post;

  /// Whether the session, household and token generation the run started
  /// under are all still current. It is asked before every request and again
  /// when the answer arrives; an answer for another session is discarded.
  final bool Function() isCurrent;

  /// Completes when the run is cancelled: the request in flight is aborted
  /// and no other is sent.
  final Future<void>? cancel;

  /// How long one request may take.
  final Duration timeout;

  static const _path = '/api/photos/v1/assets/lookup';
  static const _headers = {
    'content-type': 'application/json',
    'accept': 'application/json',
  };

  @override
  Future<Map<String, String>> lookup(List<String> blake3) async {
    final byWire = _byWireForm(blake3);
    final cancelled = _Cancelled(cancel);
    final found = <String, String>{};
    for (final asked in _chunks(byWire.keys.toList())) {
      final answer = await _ask(asked, cancelled);
      for (final entry in answer.entries) {
        for (final given in byWire[entry.key]!) {
          found[given] = entry.value;
        }
      }
    }
    return found;
  }

  Future<Map<String, String>> _ask(
    List<String> asked,
    _Cancelled cancelled,
  ) async {
    _check(cancelled);
    await _Cancelled.settle();
    // Nothing is awaited between this look and the send.
    _check(cancelled);
    final payload = utf8.encode(jsonEncode({'blake3': asked}));
    final abort = Completer<void>();
    final timer = Timer(timeout, () {
      if (!abort.isCompleted) abort.complete();
    });
    unawaited(
      cancelled.signal?.then((_) {
        if (!abort.isCompleted) abort.complete();
      }),
    );
    final http.Response response;
    try {
      final call = _post(payload, abort.future);
      // The race ends the wait at the abort whatever the transport does with
      // it; what the call says afterwards is nobody's business.
      unawaited(call.then<void>((_) {}, onError: (Object _) {}));
      response = await Future.any([
        call,
        abort.future.then<http.Response>((_) => throw const _Aborted()),
      ]);
    } on Object catch (error) {
      _check(cancelled);
      throw _failureOf(error);
    } finally {
      timer.cancel();
    }
    _check(cancelled);
    return _decode(response, asked);
  }

  void _check(_Cancelled cancelled) {
    if (cancelled.fired) {
      throw const RemoteFailure(kind: RemoteFailureKind.cancelled);
    }
    if (!isCurrent()) {
      throw const RemoteFailure(kind: RemoteFailureKind.stale);
    }
  }

  static Object _failureOf(Object error) {
    if (error is StubeProblem) return _byStatus(error.status, error.retryAfter);
    return const RemoteFailure();
  }

  static Object _byStatus(int status, Duration? retryAfter) => switch (status) {
    403 => const RemoteAccessDenied(),
    401 => const RemoteFailure(kind: RemoteFailureKind.unauthenticated),
    429 => RemoteFailure(
      kind: RemoteFailureKind.rateLimited,
      retryAfter: retryAfter,
    ),
    _ => const RemoteFailure(),
  };

  static Map<String, String> _decode(
    http.Response response,
    List<String> asked,
  ) {
    if (response.statusCode != 200) {
      throw _byStatus(
        response.statusCode,
        StubeProblem.fromResponse(response).retryAfter,
      );
    }
    final Object? body;
    try {
      body = jsonDecode(utf8.decode(response.bodyBytes));
    } on FormatException {
      throw const RemoteFailure();
    }
    final found = body is Map<String, Object?> ? body['found'] : null;
    if (found is! Map<String, Object?>) throw const RemoteFailure();
    final askedSet = asked.toSet();
    final answer = <String, String>{};
    for (final entry in found.entries) {
      final id = entry.value;
      if (!askedSet.contains(entry.key) ||
          id is! String ||
          !_assetId.hasMatch(id)) {
        throw const RemoteFailure();
      }
      answer[entry.key] = id;
    }
    return answer;
  }
}

final class _Aborted implements Exception {
  const _Aborted();
}

/// [BlobPresence] over `POST /api/v1/blobs/check`, carried by the SDK
/// uploader's own presence check (`ResumableUploader.checkPresence`), which
/// owns the request, its deadline and abort, the refused-token rules and the
/// check that the answer accounts for every hash asked and only those.
///
/// The wire (`stube-blobs` `check.rs`): `{"hashes": [...]}` of at most 1000
/// lowercase hashes, answered with `present` and `absent` lists; `403` (no
/// `core:write`) is [RemoteAccessDenied]. A hash is absent only when a
/// complete answer says so. Several answers are merged, or none is given.
///
/// Presence is the caller's account's own holdings, and a check extends the
/// claim of what it finds; the claim's expiry does not reach the planner.
final class UploaderBlobPresence implements BlobPresence {
  /// A check over [uploader], for the run that [isCurrent] and [cancel] belong to.
  UploaderBlobPresence({
    required this.uploader,
    required this.isCurrent,
    this.cancel,
  });

  /// The SDK uploader whose presence check carries the request.
  final ResumableUploader uploader;

  /// Whether the session the run started under is still current; asked before
  /// every request and again when the answer arrives.
  final bool Function() isCurrent;

  /// Completes when the run is cancelled.
  final Future<void>? cancel;

  @override
  Future<Set<String>> present(List<String> blake3) async {
    final byWire = _byWireForm(blake3);
    final cancelled = _Cancelled(cancel);
    final held = <String>{};
    for (final asked in _chunks(byWire.keys.toList())) {
      _check(cancelled);
      await _Cancelled.settle();
      // Nothing is awaited between this look and the request.
      _check(cancelled);
      final result = await uploader.checkPresence(
        asked,
        cancel: cancelled.signal,
      );
      _check(cancelled);
      switch (result) {
        case PresenceFailed(:final failure):
          throw _failureOf(failure);
        case PresenceChecked(:final present):
          for (final hash in present.keys) {
            held.addAll(byWire[hash] ?? const []);
          }
      }
    }
    return held;
  }

  void _check(_Cancelled cancelled) {
    if (cancelled.fired) {
      throw const RemoteFailure(kind: RemoteFailureKind.cancelled);
    }
    if (!isCurrent()) {
      throw const RemoteFailure(kind: RemoteFailureKind.stale);
    }
  }

  static Object _failureOf(UploadFailure failure) => switch (failure.kind) {
    UploadFailureKind.forbidden => const RemoteAccessDenied(),
    UploadFailureKind.cancelled => const RemoteFailure(
      kind: RemoteFailureKind.cancelled,
    ),
    UploadFailureKind.invalidInput => const RemoteFailure(
      kind: RemoteFailureKind.invalidInput,
    ),
    UploadFailureKind.authRetry ||
    UploadFailureKind.signInRequired ||
    UploadFailureKind.sessionUnavailable => const RemoteFailure(
      kind: RemoteFailureKind.unauthenticated,
    ),
    _ when failure is UploadServerFailure && failure.status == 429 =>
      RemoteFailure(
        kind: RemoteFailureKind.rateLimited,
        retryAfter: failure.retryAfter,
      ),
    _ => const RemoteFailure(),
  };
}
