import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';
import 'discovery_availability.dart';
import 'owner_album_contents_client.dart';

/// A search was not sent: nothing is bound, the snapshot does not confirm Photos search for this
/// account, or the session is not an account's.
final class PhotosSearchUnavailable implements Exception {
  /// Creates the signal.
  const PhotosSearchUnavailable();

  @override
  String toString() => 'PhotosSearchUnavailable: no search request was sent';
}

/// A call that went stale before or while it ran: the account session ended or the screen's
/// search generation moved on. It is a [StateError], so callers that already drop a [StateError]
/// keep working, and a caller that must tell it from any other [StateError] (a transport that
/// threw one while everything was current) matches this type and nothing wider.
final class PhotosSearchStale extends StateError {
  /// Creates the signal with the reason it went stale.
  PhotosSearchStale(super.message);
}

/// One result of a Photos search, as the media grid needs it.
final class PhotosSearchHit {
  /// Creates a hit for the module-local [assetId].
  const PhotosSearchHit({
    required this.assetId,
    required this.title,
    this.mime,
  });

  /// The asset's module-local UUID, as `thumb` and `preview` take it.
  final String assetId;

  /// What the server calls the asset.
  final String title;

  /// The asset's media type, when the server sent one.
  final String? mime;
}

/// One album found by a Photos search: its identity and name, nothing of its photos or people.
final class PhotosAlbumHit {
  /// Creates a hit for the module-local [albumId].
  const PhotosAlbumHit({required this.albumId, required this.title});

  /// The album's module-local UUID, as the album routes take it.
  final String albumId;

  /// The album's title.
  final String title;
}

/// One page of a Photos search.
final class PhotosSearchPage {
  /// Creates a page; a null [nextCursor] ends paging.
  const PhotosSearchPage({
    required this.hits,
    this.nextCursor,
    this.emptiness,
    this.probeFailure,
    this.retryProbe,
  });

  /// The page's results, in the server's order.
  final List<PhotosSearchHit> hits;

  /// The sealed cursor of the next page, forwarded as the server sent it.
  final String? nextCursor;

  /// Why an empty first page is empty; null for a page with hits, for any continuation, and
  /// while the probe has failed ([probeFailure]): a failed probe is never "no matches".
  final PhotosSearchEmptiness? emptiness;

  /// Why the probe of an empty first page failed. The search itself succeeded, so this page
  /// stays; the client never delays and never retries on its own, so the caller applies
  /// [PhotosSearchFailure.retryAfter].
  final PhotosSearchFailure? probeFailure;

  /// Re-runs only the probe of this page, for a retryable [probeFailure]; null otherwise. The
  /// search is never sent again. It is bound to the generation and support the search had: it
  /// throws a [PhotosSearchStale] without any request once the session or generation changed, a
  /// [PhotosSearchUnavailable] once support is lost, and the classified [PhotosSearchFailure]
  /// when it fails again.
  final Future<PhotosSearchEmptiness> Function()? retryProbe;
}

/// Why a first search page has no hits. Core cannot tell the two apart from the search itself.
enum PhotosSearchEmptiness {
  /// The household's Photos module is enabled and nothing matched.
  noMatches,

  /// The household's Photos module is missing or switched off.
  disabled,
}

/// How a search or probe request failed, per the design's failure matrix.
enum PhotosSearchFailureKind {
  /// A terminal 401 with the `unauthenticated` problem: the account must sign in again; the
  /// session is not ended. A 401 without that problem is [generic].
  reauthenticationRequired,

  /// A typed 403 `forbidden` or `household-required`: no access, no retry.
  denied,

  /// A typed 400 `search:invalid-cursor`: drop the cursor and offer a new search.
  invalidCursor,

  /// A typed 429: only this request waits for [PhotosSearchFailure.retryAfter].
  rateLimited,

  /// A typed 503 or a transport failure.
  unavailable,

  /// Anything else, including an untyped 403 or 404 and a body that is not JSON: never denied,
  /// disabled or no matches.
  generic,
}

/// A failed search or probe request, classified; [cause] is the original error.
final class PhotosSearchFailure implements Exception {
  /// Creates a failure of [kind].
  const PhotosSearchFailure(this.kind, this.cause, {this.retryAfter});

  /// What kind of failure it was.
  final PhotosSearchFailureKind kind;

  /// The error the transport or the problem decoder raised.
  final Object cause;

  /// The wait the server asked for, for a typed 429 or 503 that sent a usable `Retry-After`.
  final Duration? retryAfter;

  /// Whether the person may retry this one request (never automatically).
  bool get retryable => switch (kind) {
    PhotosSearchFailureKind.rateLimited ||
    PhotosSearchFailureKind.unavailable ||
    PhotosSearchFailureKind.generic => true,
    _ => false,
  };

  @override
  String toString() => 'PhotosSearchFailure($kind): $cause';
}

/// Classifies a failure of a search or probe request, or null for an error that is not one
/// (a programming error, a stale-session [StateError]): that is rethrown as it is.
///
/// Only a recognized problem `type` decides: access is never inferred from a bare status.
PhotosSearchFailure? classifyPhotosSearchFailure(Object error) {
  if (error is StubeProblem) {
    final kind = switch ((error.status, error.type)) {
      (401, 'urn:stube:problem:unauthenticated') =>
        PhotosSearchFailureKind.reauthenticationRequired,
      (403, 'urn:stube:problem:forbidden') ||
      (
        403,
        'urn:stube:problem:household-required',
      ) => PhotosSearchFailureKind.denied,
      (400, 'urn:stube:problem:search:invalid-cursor') =>
        PhotosSearchFailureKind.invalidCursor,
      (429, 'urn:stube:problem:rate-limited') =>
        PhotosSearchFailureKind.rateLimited,
      (503, 'urn:stube:problem:unavailable') =>
        PhotosSearchFailureKind.unavailable,
      _ => PhotosSearchFailureKind.generic,
    };
    return PhotosSearchFailure(
      kind,
      error,
      retryAfter:
          kind == PhotosSearchFailureKind.rateLimited ||
              kind == PhotosSearchFailureKind.unavailable
          ? error.retryAfter
          : null,
    );
  }
  if (error is http.ClientException || error is TimeoutException) {
    return PhotosSearchFailure(PhotosSearchFailureKind.unavailable, error);
  }
  if (error is FormatException) {
    return PhotosSearchFailure(PhotosSearchFailureKind.generic, error);
  }
  return null;
}

/// Whether [snapshot] lets [identity] send a Photos search: the current round ended
/// `succeeded`, confirmed this exact (origin, account), and its own `search.source_types` lists
/// `photos/asset`.
///
/// Pure. It reads the capability only through [CapabilityAvailability.confirmed], so stored
/// server info, `lastKnown` and `offered` are never consulted, and it compares no discovery
/// generation: the snapshot is the coordinator's current answer.
bool photosSearchSupported(
  DiscoverySnapshot snapshot,
  DiscoveryIdentity identity,
) => _sourceListed(snapshot, identity, 'photos/asset');

/// Whether [snapshot] lets [identity] search for albums: the same confirmation as
/// [photosSearchSupported], and `search.source_types` lists `photos/album`. A server that predates
/// the album source lists only `photos/asset`, and is never asked for albums.
bool photosAlbumSearchSupported(
  DiscoverySnapshot snapshot,
  DiscoveryIdentity identity,
) => _sourceListed(snapshot, identity, 'photos/album');

bool _sourceListed(
  DiscoverySnapshot snapshot,
  DiscoveryIdentity identity,
  String type,
) {
  final confirmation = snapshot.confirmation;
  if (snapshot.identity != identity ||
      confirmation == null ||
      confirmation.identity != identity) {
    return false;
  }
  final search = snapshot.capability('search');
  if (!search.confirmed) return false;
  final types = search.member?['source_types'];
  return types is List<Object?> && types.contains(type);
}

/// Account-bound Photos search for one session.
///
/// Like `PhotosLibraryClient`, each call is tied to the session and the screen generation at the
/// time it starts, and it never signs the account out.
///
/// Support is read from [snapshot] only, never from stored server info, `lastKnown` or
/// `offered`: the search and the household probe send only while the current snapshot confirms
/// `photos/asset` for this session's own (origin, account). The check runs immediately before
/// every actual send of those requests, including the replay after a token refresh. A token
/// refresh that a 401 started may therefore still complete, but support lost meanwhile sends
/// nothing and the call ends with [PhotosSearchUnavailable].
///
/// Thumbnails and previews are account-bound and generation-bound only, not gated on the
/// snapshot, so images for results already on screen keep loading.
///
/// A terminal 401 with the `unauthenticated` problem reaches [onReauthenticationRequired] once.
/// If that callback advances the screen generation, the in-flight call is stale and its
/// completion is dropped with a [StateError]; otherwise it ends with
/// [PhotosSearchFailureKind.reauthenticationRequired]. Neither signs the account out.
class PhotosSearchClient {
  /// Creates a client for [session]; a null session, or one without an account, sends nothing.
  PhotosSearchClient({
    required this._session,
    required this._httpClient,
    required this._isCurrent,
    required this.searchGeneration,
    required this.snapshot,
    this.onReauthenticationRequired,
  });

  final AccountSession? _session;
  final http.Client _httpClient;
  final bool Function() _isCurrent;

  /// The screen's current search generation; a call is stale once it changes.
  final int Function() searchGeneration;

  /// The availability coordinator's current snapshot.
  final DiscoverySnapshot Function() snapshot;

  /// Called once when a request ends in a terminal 401, before that call completes; the caller
  /// bumps its generation here and shows the scoped reauthentication state. The account is never
  /// signed out.
  ///
  /// A call whose generation the callback advanced is stale from then on and ends with a
  /// [PhotosSearchStale] that the caller drops, rendering nothing. A callback that leaves the generation
  /// alone makes the call end with [PhotosSearchFailureKind.reauthenticationRequired] instead.
  final Future<void> Function(AccountSession session)?
  onReauthenticationRequired;

  /// Whether a search would be sent now.
  bool get canSearch {
    final session = _session;
    if (session == null) return false;
    return photosSearchSupported(snapshot(), _identityOf(session));
  }

  /// Whether an album search would be sent now.
  bool get canSearchAlbums {
    final session = _session;
    if (session == null) return false;
    return photosAlbumSearchSupported(snapshot(), _identityOf(session));
  }

  /// Reads the first page (up to [albumSearchLimit]) of `photos/album` results for [query],
  /// trimmed. Like [search], it throws [ArgumentError] for a blank query, a
  /// [PhotosSearchUnavailable] without a request when [canSearchAlbums] is false, a
  /// [PhotosSearchStale] for a stale call, a [FormatException] for an id that is not an album's and
  /// a classified [PhotosSearchFailure] for a failed request. The album part never probes the
  /// household: an empty answer is an empty list.
  Future<List<PhotosAlbumHit>> searchAlbums({
    required String query,
    Future<void>? abortTrigger,
  }) async {
    final trimmed = query.trim();
    if (trimmed.isEmpty) {
      throw ArgumentError.value(query, 'query', 'Search needs a query');
    }
    final session = _session;
    if (session == null || !canSearchAlbums) {
      throw const PhotosSearchUnavailable();
    }
    final generation = searchGeneration();
    bool isFresh() => searchGeneration() == generation;
    _checkCurrent(isFresh);
    final api = _api(session, isFresh, () => canSearchAlbums);
    final SearchResponse response;
    try {
      response = await api.search(
        query: trimmed,
        type: 'photos/album',
        limit: albumSearchLimit,
        abortTrigger: abortTrigger,
      );
    } on Object catch (error) {
      throw _failure(error, isFresh);
    }
    _checkCurrent(isFresh);
    return [
      for (final item in response.items)
        PhotosAlbumHit(albumId: _localAlbumId(item.id), title: item.title),
    ];
  }

  /// How many albums one search asks for; the first page only.
  static const albumSearchLimit = 50;

  /// Reads one page of `photos/asset` results for [query], trimmed, from [cursor] or the start.
  ///
  /// An empty or blank query is never sent. Throws [PhotosSearchUnavailable] without a request
  /// when [canSearch] is false, a [FormatException] for a hit whose id is not a Photos asset's,
  /// and a [PhotosSearchStale] when the session or generation went stale, for a failure as for a success.
  /// A 200 whose JSON parses but has the wrong shape is a retryable [PhotosSearchFailureKind.generic]
  /// failure of that request, probe included; no other error is converted.
  ///
  /// [abortTrigger] closes the request in flight, the probe included, when it completes before the
  /// answer, so a search the caller replaced stops using the connection; the call then ends as
  /// the failure of a closed request, which the caller drops as it drops any stale answer.
  /// [photosKnownEnabled] says the caller already knows the household's Photos is on, so an empty
  /// first page is [PhotosSearchEmptiness.noMatches] without the probe request.
  ///
  /// [probeHeldFor] lets the caller say how much longer the probe of an empty first page has to
  /// wait for its own `Retry-After` (null or zero: not at all). It is read right before the
  /// automatic probe and again before a [PhotosSearchPage.retryProbe]; while the probe waits,
  /// nothing is sent for it, an empty page ends with an unknown [PhotosSearchPage.emptiness] and a
  /// retryable [PhotosSearchPage.probeFailure] that carries the remaining wait, and a page with
  /// hits is unaffected.
  Future<PhotosSearchPage> search({
    required String query,
    String? cursor,
    Duration? Function()? probeHeldFor,
    Future<void>? abortTrigger,
    bool photosKnownEnabled = false,
  }) async {
    final trimmed = query.trim();
    if (trimmed.isEmpty) {
      throw ArgumentError.value(query, 'query', 'Search needs a query');
    }
    final session = _session;
    if (session == null || !canSearch) throw const PhotosSearchUnavailable();
    final generation = searchGeneration();
    bool isFresh() => searchGeneration() == generation;
    _checkCurrent(isFresh);
    final api = _api(session, isFresh, () => canSearch);
    final SearchResponse response;
    try {
      response = await api.search(
        query: trimmed,
        type: 'photos/asset',
        cursor: cursor,
        abortTrigger: abortTrigger,
      );
    } on Object catch (error) {
      throw _failure(error, isFresh);
    }
    _checkCurrent(isFresh);
    final hits = [
      for (final item in response.items)
        PhotosSearchHit(
          assetId: _localAssetId(item.id),
          title: item.title,
          mime: item.mime,
        ),
    ];
    PhotosSearchEmptiness? emptiness;
    PhotosSearchFailure? probeFailure;
    if (hits.isEmpty && cursor == null) {
      try {
        if (photosKnownEnabled) {
          emptiness = PhotosSearchEmptiness.noMatches;
        } else {
          _checkProbeNotHeld(probeHeldFor);
          emptiness = await _probe(api, isFresh, abortTrigger);
        }
      } on PhotosSearchFailure catch (failure) {
        probeFailure = failure;
      }
    }
    return PhotosSearchPage(
      hits: hits,
      nextCursor: response.nextCursor,
      emptiness: emptiness,
      probeFailure: probeFailure,
      retryProbe: probeFailure?.retryable ?? false
          ? () async {
              _checkCurrent(isFresh);
              _checkProbeNotHeld(probeHeldFor);
              return await _probe(api, isFresh, abortTrigger);
            }
          : null,
    );
  }

  /// Throws the retryable failure of a probe that still has to wait, before anything is sent.
  static void _checkProbeNotHeld(Duration? Function()? probeHeldFor) {
    final remaining = probeHeldFor?.call();
    if (remaining == null || remaining <= Duration.zero) return;
    throw PhotosSearchFailure(
      PhotosSearchFailureKind.rateLimited,
      StubeProblem(
        type: 'urn:stube:problem:rate-limited',
        title: 'Too many requests',
        status: 429,
        retryAfter: remaining,
      ),
      retryAfter: remaining,
    );
  }

  /// One `listHouseholdModules` call for an empty first page, never the Library bucket list: a
  /// member sees only enabled modules, so a missing or switched-off `photos` item is disabled.
  Future<PhotosSearchEmptiness> _probe(
    _PhotosApi api,
    bool Function() isFresh,
    Future<void>? abortTrigger,
  ) async {
    _checkCurrent(isFresh);
    final ModulesPage modules;
    try {
      modules = await api.modules(abortTrigger: abortTrigger);
    } on Object catch (error) {
      throw _failure(error, isFresh);
    }
    _checkCurrent(isFresh);
    return modules.items.any((m) => m.id == 'photos' && m.enabled)
        ? PhotosSearchEmptiness.noMatches
        : PhotosSearchEmptiness.disabled;
  }

  /// Whether the household's photos are still being read for the first time, so that a search by
  /// what a photo shows can miss some.
  ///
  /// False on a server without the route. Any other failure is thrown.
  Future<bool> stillReading() async {
    final session = _session;
    if (session == null || !canSearch) throw const PhotosSearchUnavailable();
    final generation = searchGeneration();
    bool isFresh() => searchGeneration() == generation;
    _checkCurrent(isFresh);
    final PhotosStatus status;
    try {
      status = await _api(session, isFresh, () => canSearch).status();
    } on StubeProblem catch (problem) {
      if (problem.status != 404) throw _failure(problem, isFresh);
      _checkCurrent(isFresh);
      return false;
    } on Object catch (error) {
      throw _failure(error, isFresh);
    }
    _checkCurrent(isFresh);
    return status.intelligence?.semantic.reading ?? false;
  }

  _PhotosApi _api(
    AccountSession session,
    bool Function() isFresh,
    bool Function() supported,
  ) => _PhotosApi(
    StubeClient(
      baseUrl: session.server.origin,
      httpClient: _SupportGuardedClient(_httpClient, supported),
      auth: AccountSessionAuthHandler(
        session,
        isCurrent: _isCurrent,
        isFresh: isFresh,
        onAuthenticationFailure: _reauthenticate,
      ),
    ),
  );

  /// A stale session or generation wins over any failure; otherwise the classified failure, or
  /// the error itself when it is not a request failure.
  Object _failure(Object error, bool Function() isFresh) {
    _checkCurrent(isFresh);
    return classifyPhotosSearchFailure(error) ?? error;
  }

  /// Opens the `thumb` stream of a hit through the shared account-bound thumbnail path: no
  /// version, because a search hit has no `thumb_v`.
  Future<Stream<List<int>>> getThumbnail({
    required String assetId,
    ThumbnailTransfer? transfer,
    bool Function()? canSendRequest,
  }) => _open('thumb', assetId, transfer, canSendRequest);

  /// Opens the `preview` stream of a hit, the same way as [getThumbnail].
  Future<Stream<List<int>>> getPreview({
    required String assetId,
    ThumbnailTransfer? transfer,
    bool Function()? canSendRequest,
  }) => _open('preview', assetId, transfer, canSendRequest);

  Future<Stream<List<int>>> _open(
    String variant,
    String assetId,
    ThumbnailTransfer? transfer,
    bool Function()? canSendRequest,
  ) async {
    final session = _session;
    if (session == null) throw const PhotosSearchUnavailable();
    final generation = searchGeneration();
    return await OwnerAlbumContentsClient(
      session: session,
      httpClient: _httpClient,
      isCurrent: _isCurrent,
      onAuthenticationFailure: (_) async {},
      endSessionOnAuthenticationFailure: false,
      onReauthenticationRequired: onReauthenticationRequired,
    ).getAssetThumbnail(
      assetId: assetId,
      variant: variant,
      isFresh: () => searchGeneration() == generation,
      transfer: transfer,
      canSendRequest: canSendRequest,
    );
  }

  Future<void> _reauthenticate(AccountSession session) =>
      onReauthenticationRequired?.call(session) ?? Future<void>.value();

  void _checkCurrent(bool Function() isFresh) {
    if (!_isCurrent()) {
      throw PhotosSearchStale('account session is no longer active');
    }
    if (!isFresh()) {
      throw PhotosSearchStale(
        'request refresh generation is no longer current',
      );
    }
  }

  static DiscoveryIdentity _identityOf(AccountSession session) =>
      DiscoveryIdentity(
        origin: session.server.origin,
        accountKey: session.record.accountKey,
      );

  static const _prefix = 'stube:photos:asset:';
  static final _uuid = RegExp(
    r'^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$',
  );

  static const _albumPrefix = 'stube:photos:album:';

  static String _localAlbumId(String id) {
    final local = id.startsWith(_albumPrefix)
        ? id.substring(_albumPrefix.length)
        : '';
    if (!_uuid.hasMatch(local)) {
      throw FormatException('Not a Photos album id', id);
    }
    return local;
  }

  static String _localAssetId(String id) {
    final local = id.startsWith(_prefix) ? id.substring(_prefix.length) : '';
    if (!_uuid.hasMatch(local)) {
      throw FormatException('Not a Photos asset id', id);
    }
    return local;
  }
}

/// The requests of a Photos search, over the generated runtime client.
///
/// [search] and [modules] are the generated `CoreApi` calls, written out so the
/// decode of a 200 body can be told apart from everything else that can throw around it: a body
/// that parses as JSON but has the wrong shape throws a [TypeError] out of the generated
/// `fromJson`, and only that is turned into a generic [PhotosSearchFailure]. A transport, auth or
/// programming error is never converted.
final class _PhotosApi {
  _PhotosApi(this._client);

  final StubeClient _client;

  Future<SearchResponse> search({
    required String query,
    required String type,
    String? cursor,
    int? limit,
    Future<void>? abortTrigger,
  }) => _client.get<SearchResponse>(
    '/api/v1/search',
    query: {
      'query': query,
      'type': type,
      'cursor': cursor,
      'limit': limit?.toString(),
    },
    decode: (json) => _decoded(json, (map) => SearchResponse.fromJson(map)),
    abortTrigger: abortTrigger,
  );

  Future<ModulesPage> modules({Future<void>? abortTrigger}) =>
      _client.get<ModulesPage>(
        '/api/v1/household/modules',
        decode: (json) => _decoded(json, (map) => ModulesPage.fromJson(map)),
        abortTrigger: abortTrigger,
      );

  Future<PhotosStatus> status() => PhotosApi(_client).getPhotosStatus();

  static T _decoded<T>(Object? json, T Function(Map<String, dynamic>) decode) {
    try {
      return decode(json as Map<String, dynamic>);
    } on TypeError catch (error) {
      throw PhotosSearchFailure(PhotosSearchFailureKind.generic, error);
    }
  }
}

/// Sends a search request only while [allowed] still holds when the request is about to leave.
///
/// Every actual transport send of a search passes through here, the replay after a successful
/// token refresh included, so support lost during the refresh sends nothing. Throws
/// [PhotosSearchUnavailable] instead of sending.
final class _SupportGuardedClient extends http.BaseClient {
  _SupportGuardedClient(this._inner, this._allowed);

  final http.Client _inner;
  final bool Function() _allowed;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    if (!_allowed()) throw const PhotosSearchUnavailable();
    return _inner.send(request);
  }
}
