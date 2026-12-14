import 'dart:async';
import 'dart:collection';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

/// A thumbnail transport was withheld by its owner's active retry deadline.
final class OwnerAlbumThumbnailRequestDeferred implements Exception {
  /// Creates the retry-deadline signal.
  const OwnerAlbumThumbnailRequestDeferred();
}

/// Authenticated, account-bound reads for one owner's album contents.
///
/// Each call reads one page. Opening or refreshing an album passes no cursor;
/// callers use the returned cursor only to request subsequent pages.
class OwnerAlbumContentsClient {
  /// Creates a client bound to one exact account session.
  const OwnerAlbumContentsClient({
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    this.endSessionOnAuthenticationFailure = true,
    this.onReauthenticationRequired,
  });

  /// The account and server whose album contents can be read.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Whether this exact session is still active in its app.
  final bool Function() isCurrent;

  /// Account-scoped session end after a refresh and replay both fail.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Reports a Library-scoped reauthentication state without ending the session.
  final Future<void> Function(AccountSession session)?
  onReauthenticationRequired;

  /// Whether a confirmed authentication failure ends this account session.
  /// Library reads disable this and return the 401 to their scoped caller.
  final bool endSessionOnAuthenticationFailure;

  /// Reads one page of owner-only assets for [albumId].
  ///
  /// A null [cursor] always makes a fresh first-page request. The API does not
  /// currently support conditional page validators.
  Future<PhotosAlbumAssetPage> listAlbumAssets({
    required String albumId,
    String? cursor,
    int? limit,
  }) async {
    await _prepareRequest();
    final api = PhotosApi(_client());
    final page = await api.listAlbumAssets(
      id: albumId,
      cursor: cursor,
      limit: limit,
    );
    _checkCurrent();
    return page;
  }

  /// Reads the server's current online timeline bucket index.
  Future<PhotosTimelineBucketList> listTimelineBuckets({
    bool Function()? isFresh,
  }) async {
    await _prepareReadForPolicy(isFresh: isFresh);
    try {
      final result = await PhotosApi(
        _client(isFresh: isFresh, transport: _guardedTransport(isFresh)),
      ).listTimelineBuckets();
      _checkCurrent(isFresh: isFresh);
      return result;
    } on Object {
      _checkCurrent(isFresh: isFresh);
      rethrow;
    }
  }

  /// Reads one complete online timeline bucket.
  Future<PhotosTimelineBucketContents> getTimelineBucket({
    required String key,
    bool Function()? isFresh,
  }) async {
    await _prepareReadForPolicy(isFresh: isFresh);
    try {
      final result = await PhotosApi(
        _client(isFresh: isFresh, transport: _guardedTransport(isFresh)),
      ).getTimelineBucket(key: key);
      _checkCurrent(isFresh: isFresh);
      return result;
    } on Object {
      _checkCurrent(isFresh: isFresh);
      rethrow;
    }
  }

  /// Opens the authenticated thumbnail stream for an owner album asset.
  ///
  /// The stream is checked as it is consumed, so switching sessions while the
  /// response is in flight prevents old-account bytes from reaching the UI.
  /// [canSendRequest] is checked immediately before each underlying transport
  /// send, including a replay after authentication refresh. A false result
  /// throws [OwnerAlbumThumbnailRequestDeferred] without sending the request.
  Future<Stream<List<int>>> getAssetThumbnail({
    required String assetId,
    required String variant,
    String? version,
    bool Function()? canSendRequest,
    bool Function()? isFresh,
  }) async {
    final localId = _localAssetId(assetId);
    await _prepareReadForPolicy(isFresh: isFresh);
    final Stream<List<int>> stream;
    try {
      final requestTransport = _guardedTransport(
        isFresh,
        canSendRequest: canSendRequest,
      );
      stream = await PhotosApi(
        _client(transport: requestTransport, isFresh: isFresh),
      ).getAssetThumbnail(id: localId, variant: variant, v: version);
    } on Object {
      if (!endSessionOnAuthenticationFailure) {
        _checkCurrent(isFresh: isFresh);
      }
      rethrow;
    }
    if (!isCurrent()) {
      unawaited(_cancelStream(stream));
      throw StateError('account session is no longer active');
    }
    if (isFresh != null && !isFresh()) {
      unawaited(_cancelStream(stream));
      throw StateError('request refresh generation is no longer current');
    }
    return _guardStream(stream, isFresh: isFresh);
  }

  StubeClient _client({http.Client? transport, bool Function()? isFresh}) =>
      StubeClient(
        baseUrl: session.server.origin,
        httpClient: transport ?? httpClient,
        auth: AccountSessionAuthHandler(
          session,
          isCurrent: isCurrent,
          isFresh: isFresh,
          onAuthenticationFailure: _handleAuthenticationFailure,
        ),
      );

  http.Client _guardedTransport(
    bool Function()? isFresh, {
    bool Function()? canSendRequest,
  }) => isFresh == null && canSendRequest == null
      ? httpClient
      : _OwnerAlbumThumbnailSendGuard(
          httpClient,
          isCurrent: isCurrent,
          isFresh: isFresh ?? () => true,
          canSendRequest: canSendRequest ?? () => true,
        );

  Future<void> _handleAuthenticationFailure(AccountSession activeSession) {
    if (endSessionOnAuthenticationFailure) {
      return onAuthenticationFailure(activeSession);
    }
    return onReauthenticationRequired?.call(activeSession) ??
        Future<void>.value();
  }

  Future<void> _prepareReadForPolicy({bool Function()? isFresh}) async {
    if (endSessionOnAuthenticationFailure) {
      await _prepareRequest(isFresh: isFresh);
      return;
    }
    try {
      await _prepareRequest(isFresh: isFresh);
    } on Object {
      _checkCurrent(isFresh: isFresh);
      rethrow;
    }
  }

  Future<void> _prepareRequest({bool Function()? isFresh}) async {
    _checkCurrent(isFresh: isFresh);
    final String? token;
    try {
      token = await session.tokens.accessTokenFor();
    } on Object {
      _checkCurrent(isFresh: isFresh);
      if (session.tokens.serverConfirmedRevocation) {
        await _handleAuthenticationFailure(session);
        throw const StubeProblem(
          type: 'urn:stube:problem:unauthenticated',
          title: 'Sign in required',
          status: 401,
        );
      }
      throw sessionRefreshUnavailable;
    }
    if (token == null) {
      _checkCurrent(isFresh: isFresh);
      if (session.tokens.serverConfirmedRevocation) {
        await _handleAuthenticationFailure(session);
        throw const StubeProblem(
          type: 'urn:stube:problem:unauthenticated',
          title: 'Sign in required',
          status: 401,
        );
      }
      throw sessionRefreshUnavailable;
    }
    _checkCurrent(isFresh: isFresh);
  }

  void _checkCurrent({bool Function()? isFresh}) {
    if (!isCurrent()) throw StateError('account session is no longer active');
    if (isFresh != null && !isFresh()) {
      throw StateError('request refresh generation is no longer current');
    }
  }

  Stream<List<int>> _guardStream(
    Stream<List<int>> source, {
    bool Function()? isFresh,
  }) {
    final events = Queue<(List<int>?, Object?, StackTrace?)>();
    late StreamSubscription<List<int>> sourceSubscription;
    Future<void>? cancellation;
    Future<void>? observedCancellation;
    late StreamController<List<int>> output;
    var paused = false;
    var canceled = false;
    var closed = false;
    var sourceDone = false;
    var drainScheduled = false;

    Future<void> cancelSource() {
      cancellation ??= Future<void>.sync(sourceSubscription.cancel);
      observedCancellation ??= cancellation!.then<void>(
        (_) {},
        onError: (_, _) {},
      );
      return observedCancellation!;
    }

    void failStale(Object error, StackTrace stackTrace) {
      if (canceled || closed) return;
      events.clear();
      closed = true;
      unawaited(cancelSource());
      output.addError(error, stackTrace);
      unawaited(output.close());
    }

    void drain() {
      if (paused || canceled || closed) return;
      while (events.isNotEmpty && !paused && !canceled && !closed) {
        final (bytes, error, stackTrace) = events.removeFirst();
        try {
          _checkCurrent(isFresh: isFresh);
        } on Object catch (staleError, staleStackTrace) {
          failStale(staleError, staleStackTrace);
          return;
        }
        if (error == null) {
          output.add(bytes!);
        } else {
          output.addError(error, stackTrace!);
        }
      }
      if (sourceDone && events.isEmpty && !paused && !closed && !canceled) {
        try {
          _checkCurrent(isFresh: isFresh);
        } on Object catch (error, stackTrace) {
          failStale(error, stackTrace);
          return;
        }
        closed = true;
        unawaited(output.close());
      }
    }

    void scheduleDrain() {
      if (drainScheduled || paused || canceled || closed) return;
      drainScheduled = true;
      scheduleMicrotask(() {
        drainScheduled = false;
        drain();
      });
    }

    output = StreamController<List<int>>(
      sync: true,
      onListen: () {
        sourceSubscription = source.listen(
          (bytes) {
            if (canceled || closed) return;
            events.add((bytes, null, null));
            scheduleDrain();
          },
          onError: (Object error, StackTrace stackTrace) {
            if (canceled || closed) return;
            events.add((null, error, stackTrace));
            scheduleDrain();
          },
          onDone: () {
            sourceDone = true;
            scheduleDrain();
          },
        );
      },
      onPause: () {
        paused = true;
        sourceSubscription.pause();
      },
      onResume: () {
        paused = false;
        sourceSubscription.resume();
        scheduleDrain();
      },
      onCancel: () {
        canceled = true;
        events.clear();
        unawaited(cancelSource());
      },
    );
    return output.stream;
  }

  Future<void> _cancelStream(Stream<List<int>> source) async {
    try {
      await source.listen((_) {}).cancel();
    } on Object {
      // Preserve the stale-session error while still attempting body cleanup.
    }
  }

  String _localAssetId(String id) {
    const globalPrefix = 'stube:photos:asset:';
    final String localId;
    if (id.startsWith('stube:')) {
      if (!id.startsWith(globalPrefix)) {
        throw ArgumentError.value(
          id,
          'assetId',
          'Expected a Photos asset global ID',
        );
      }
      localId = id.substring(globalPrefix.length);
    } else {
      localId = id;
    }
    if (!_uuid.hasMatch(localId)) {
      throw ArgumentError.value(id, 'assetId', 'Expected a UUID');
    }
    return localId;
  }

  static final _uuid = RegExp(
    r'^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$',
  );
}

class _OwnerAlbumThumbnailSendGuard extends http.BaseClient {
  _OwnerAlbumThumbnailSendGuard(
    this._delegate, {
    required this.isCurrent,
    required this.isFresh,
    required this.canSendRequest,
  });

  final http.Client _delegate;
  final bool Function() isCurrent;
  final bool Function() isFresh;
  final bool Function() canSendRequest;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    if (!isCurrent()) throw StateError('account session is no longer active');
    if (!isFresh()) {
      throw StateError('request refresh generation is no longer current');
    }
    if (!canSendRequest()) {
      throw const OwnerAlbumThumbnailRequestDeferred();
    }
    return _delegate.send(request);
  }

  @override
  void close() {}
}
