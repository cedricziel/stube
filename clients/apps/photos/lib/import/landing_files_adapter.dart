import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart'
    show
        AccountSession,
        FilesBackupClient,
        ObjectSharing,
        RequestDeadline,
        RequestPastDeadline,
        SharingClient,
        StubeProblem;

import 'landing_folder.dart';
import 'remote_access.dart';

const _nameConflict = 'urn:stube:problem:files:name-conflict';
const _notFound = 'urn:stube:problem:not-found';

/// The questions "is this run still the one the request is for?" and "was it
/// cancelled?", asked before every request that leaves the app.
///
/// [isCurrent] must compose everything that makes an answer meaningless once it
/// changes: the account, the household, the token generation and the ACL epoch
/// of the run. A run is over once [cancel] completes, with a value or an error.
final class LandingGuard {
  /// A guard for one run.
  LandingGuard({
    required this.isCurrent,
    Future<void>? cancel,
    this.timeout = const Duration(seconds: 60),
  }) {
    signal = cancel?.then<void>(
      (_) => _fired = true,
      onError: (Object _) => _fired = true,
    );
  }

  /// Whether the run's account, household, token and ACL epoch still hold.
  final bool Function() isCurrent;

  /// How long one request may take.
  final Duration timeout;

  /// The run's cancellation with its error handled; null when there is none.
  late final Future<void>? signal;

  bool _fired = false;

  /// Throws [RemoteFailure] when the run is cancelled (kind `cancelled`, which
  /// wins) or no longer current (kind `stale`).
  void check() {
    if (_fired) throw const RemoteFailure(kind: RemoteFailureKind.cancelled);
    if (!isCurrent()) throw const RemoteFailure(kind: RemoteFailureKind.stale);
  }

  /// One turn of the event loop, so a cancel that was already complete is seen.
  Future<void> settle() => Future<void>.microtask(() {});

  /// [inner] with every request guarded: the SDK clients may send several
  /// requests for one call (a retry after a `409`, a refreshed token, the two
  /// sharing lists), so the guard sits under all of them.
  http.Client wrap(http.Client inner) => _GuardedClient(inner, this);
}

final class _Aborted implements Exception {
  const _Aborted();
}

// Every request: look, take one turn, look again, send with nothing awaited
// in between, abort on cancel or timeout, read the whole answer under the same
// abort, and look once more before the answer is handed on. A transport error
// leaves as a fixed-text ClientException (the SDK may retry a create under its
// idempotency key), everything else as a RemoteFailure that is never retried.
final class _GuardedClient extends http.BaseClient {
  _GuardedClient(this._inner, this._guard);

  final http.Client _inner;
  final LandingGuard _guard;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    // The deadline the caller gave this request, if any: a local of this call, read
    // before the first await, never kept on the guard or the client.
    final deadline = RequestDeadline.current;
    _guard.check();
    final bytes = await request.finalize().toBytes();
    await _guard.settle();
    _guard.check();
    // The last look: the awaits above are over and nothing is awaited from here to the
    // send, so a request that leaves does so within its deadline. A cancel or a stale
    // run was reported by the checks above and wins.
    try {
      RequestDeadline.checkBeforeSend(deadline);
    } on RequestPastDeadline {
      rethrow;
    } on Object {
      throw http.ClientException('the request failed');
    }
    final abort = Completer<void>();
    final timer = Timer(_guard.timeout, () {
      if (!abort.isCompleted) abort.complete();
    });
    unawaited(
      _guard.signal?.then((_) {
        if (!abort.isCompleted) abort.complete();
      }),
    );
    final copy = http.AbortableRequest(
      request.method,
      request.url,
      abortTrigger: abort.future,
    )..headers.addAll(request.headers);
    copy
      ..followRedirects = request.followRedirects
      ..maxRedirects = request.maxRedirects
      ..persistentConnection = request.persistentConnection
      ..bodyBytes = bytes;
    Future<T> raced<T>(Future<T> call) {
      unawaited(call.then<void>((_) {}, onError: (Object _) {}));
      return Future.any([
        call,
        abort.future.then<T>((_) => throw const _Aborted()),
      ]);
    }

    try {
      final response = await raced(_inner.send(copy));
      final body = await raced(response.stream.toBytes());
      _guard.check();
      return http.StreamedResponse(
        Stream.value(body),
        response.statusCode,
        contentLength: body.length,
        request: request,
        headers: response.headers,
        isRedirect: response.isRedirect,
        persistentConnection: response.persistentConnection,
        reasonPhrase: response.reasonPhrase,
      );
    } on RemoteFailure {
      rethrow;
    } on Object catch (error) {
      _guard.check();
      if (error is _Aborted) throw const RemoteFailure();
      throw http.ClientException('the request failed');
    } finally {
      timer.cancel();
    }
  }
}

/// [LandingFiles] over the SDK's Files and sharing clients.
///
/// The wire (all under the account's own server):
/// `GET /api/files/v1/spaces` (the one `home` item's `root`),
/// `GET /api/files/v1/nodes/{uuid}` (`404 not-found` for a missing, trashed or
/// invisible node, so those cannot be told apart; a `200` that is not a folder
/// is not a landing folder either), `GET /api/files/v1/nodes/{uuid}/path` (the
/// visible chain, outermost first, ending at the node; it starts below the
/// root when the caller does not see the root),
/// `POST /api/files/v1/folders` with `{parent, name}` and no `ensure`
/// (`409 urn:stube:problem:files:name-conflict` for a taken name), and
/// `GET /api/v1/shares` and `GET /api/v1/share-links` with `object` (one item
/// or a next cursor is "shared").
///
/// [SdkLandingFiles.forSession] is the one way to build it: it makes both SDK
/// clients itself, over one session and under one [LandingGuard], so a caller
/// cannot leave a client unguarded or mix two sessions. The guard sits under
/// every request inside an SDK call; here every call also looks at [guard]
/// before and after it, a failure is read only after that look, and nothing a
/// request said survives a run that was cancelled or is no longer current.
///
/// Anything that is not a clear answer is a [RemoteFailure]; a `403` is
/// [RemoteAccessDenied]. A missing folder is `null` only for the documented
/// `404 not-found`; a conflict is only the exact documented `409`.
final class SdkLandingFiles implements LandingFiles {
  /// The adapter for one run of [session]'s account.
  ///
  /// Both SDK clients go to the session's own server with its token over
  /// [httpClient], and send nothing once [isCurrent] says the run no longer
  /// holds: it is asked before and after every request, so it must compose the
  /// account, household, token generation, ACL epoch and policy of the run.
  /// [cancel] ends the run when it completes, with a value or an error; one
  /// request may take [timeout].
  factory SdkLandingFiles.forSession(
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
    final guarded = guard.wrap(httpClient);
    return SdkLandingFiles._(
      FilesBackupClient.forSession(
        session,
        httpClient: guarded,
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      ),
      SharingClient.forSession(
        session,
        httpClient: guarded,
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      ),
      guard,
    );
  }

  SdkLandingFiles._(this._files, this._sharing, this._guard);

  final FilesBackupClient _files;
  final SharingClient _sharing;
  final LandingGuard _guard;

  // What the last sharing read said, kept for the one call that follows it for
  // the same folder: the SDK answers both lists in one call, the seam asks for
  // them one after the other.
  String? _memoFolder;
  ObjectSharing? _memo;

  Future<T> _run<T>(Future<T> Function() call) async {
    await _guard.settle();
    _guard.check();
    final T answer;
    try {
      answer = await call();
    } on Object catch (error) {
      _guard.check();
      throw _failure(error);
    }
    _guard.check();
    return answer;
  }

  static Object _failure(Object error) {
    if (error is RemoteAccessDenied ||
        error is FolderNameTaken ||
        error is RemoteFailure) {
      return error;
    }
    if (error is StubeProblem) {
      return switch (error.status) {
        403 => const RemoteAccessDenied(),
        401 => const RemoteFailure(kind: RemoteFailureKind.unauthenticated),
        429 => RemoteFailure(
          kind: RemoteFailureKind.rateLimited,
          retryAfter: error.retryAfter,
        ),
        _ => const RemoteFailure(),
      };
    }
    return const RemoteFailure();
  }

  @override
  Future<String> homeRoot() => _run(_files.homeRoot);

  @override
  Future<String> createFolder(NewFolderRequest request) => _run(() async {
    try {
      return (await _files.createFolder(
        parent: request.parent,
        name: request.name,
      )).id;
    } on StubeProblem catch (problem) {
      if (problem.status == 409 && problem.type == _nameConflict) {
        _guard.check();
        throw const FolderNameTaken();
      }
      rethrow;
    }
  });

  @override
  Future<LandingFolderInfo?> folder(String id) => _run(() async {
    try {
      final node = await _files.getNode(id);
      return node.kind == 'folder' ? LandingFolderInfo(name: node.name) : null;
    } on StubeProblem catch (problem) {
      if (problem.status == 404 && problem.type == _notFound) return null;
      rethrow;
    }
  });

  @override
  Future<List<String>> chain(String id) => _run(() async {
    final path = await _files.nodePath(id);
    return [for (final step in path.items) step.id];
  });

  @override
  Future<int> shareCount(String folderId) async =>
      (await _read(folderId)).grants ? 1 : 0;

  @override
  Future<int> linkCount(String folderId) async =>
      (await _read(folderId, reuse: true)).publicLinks ? 1 : 0;

  @override
  Future<List<String>> audience(String folderId) =>
      _run(() => _sharing.entries(folderId));

  Future<ObjectSharing> _read(String id, {bool reuse = false}) async {
    final kept = _memoFolder == id ? _memo : null;
    _memoFolder = null;
    _memo = null;
    if (reuse && kept != null) {
      _guard.check();
      return kept;
    }
    final read = await _run(() => _sharing.of(id));
    if (!reuse) {
      _memoFolder = id;
      _memo = read;
    }
    return read;
  }
}
