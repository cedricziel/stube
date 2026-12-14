import 'dart:async';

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
  });

  /// The account and server whose album contents can be read.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Whether this exact session is still active in its app.
  final bool Function() isCurrent;

  /// Account-scoped session end after a refresh and replay both fail.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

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
  }) async {
    final localId = _localAssetId(assetId);
    await _prepareRequest();
    final requestTransport = canSendRequest == null
        ? httpClient
        : _OwnerAlbumThumbnailSendGuard(
            httpClient,
            isCurrent: isCurrent,
            canSendRequest: canSendRequest,
          );
    final stream = await PhotosApi(_client(transport: requestTransport))
        .getAssetThumbnail(id: localId, variant: variant, v: version);
    if (!isCurrent()) {
      await _cancelStream(stream);
      throw StateError('account session is no longer active');
    }
    return _guardStream(stream);
  }

  StubeClient _client({http.Client? transport}) => StubeClient(
    baseUrl: session.server.origin,
    httpClient: transport ?? httpClient,
    auth: AccountSessionAuthHandler(
      session,
      isCurrent: isCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
    ),
  );

  Future<void> _prepareRequest() async {
    _checkCurrent();
    final String? token;
    try {
      token = await session.tokens.accessTokenFor();
    } on Object {
      _checkCurrent();
      if (session.tokens.serverConfirmedRevocation) {
        await onAuthenticationFailure(session);
        throw const StubeProblem(
          type: 'urn:stube:problem:unauthenticated',
          title: 'Sign in required',
          status: 401,
        );
      }
      throw sessionRefreshUnavailable;
    }
    if (token == null) {
      _checkCurrent();
      if (session.tokens.serverConfirmedRevocation) {
        await onAuthenticationFailure(session);
        throw const StubeProblem(
          type: 'urn:stube:problem:unauthenticated',
          title: 'Sign in required',
          status: 401,
        );
      }
      throw sessionRefreshUnavailable;
    }
    _checkCurrent();
  }

  void _checkCurrent() {
    if (!isCurrent()) throw StateError('account session is no longer active');
  }

  Stream<List<int>> _guardStream(Stream<List<int>> source) =>
      Stream<List<int>>.multi((controller) {
        StreamSubscription<List<int>>? subscription;
        var canceled = false;
        var closed = false;
        var cancelRequested = false;

        Future<void> cancelSource() async {
          cancelRequested = true;
          await subscription?.cancel();
        }

        void failStale(Object error, StackTrace stackTrace) {
          if (canceled || closed) return;
          closed = true;
          controller.addError(error, stackTrace);
          controller.close();
          unawaited(cancelSource());
        }

        controller.onCancel = () async {
          canceled = true;
          await cancelSource();
        };

        subscription = source.listen(
          (bytes) {
            if (canceled || closed) return;
            try {
              _checkCurrent();
            } on Object catch (error, stackTrace) {
              failStale(error, stackTrace);
              return;
            }
            controller.add(bytes);
          },
          onError: (Object error, StackTrace stackTrace) {
            if (canceled || closed) return;
            try {
              _checkCurrent();
            } on Object catch (staleError, staleStackTrace) {
              failStale(staleError, staleStackTrace);
              return;
            }
            controller.addError(error, stackTrace);
          },
          onDone: () {
            if (canceled || closed) return;
            try {
              _checkCurrent();
            } on Object catch (error, stackTrace) {
              failStale(error, stackTrace);
              return;
            }
            closed = true;
            controller.close();
          },
        );
        if (cancelRequested) unawaited(subscription.cancel());
      });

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
    required this.canSendRequest,
  });

  final http.Client _delegate;
  final bool Function() isCurrent;
  final bool Function() canSendRequest;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    if (!isCurrent()) throw StateError('account session is no longer active');
    if (!canSendRequest()) {
      throw const OwnerAlbumThumbnailRequestDeferred();
    }
    return _delegate.send(request);
  }

  @override
  void close() {}
}
