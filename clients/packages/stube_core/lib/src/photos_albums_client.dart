import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

const _uuid = '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}';
final _albumId = RegExp('^stube:photos:album:($_uuid)\$');
final _assetId = RegExp('^stube:photos:asset:$_uuid\$');

// What the server does with an `Idempotency-Key`: a structured-field string of at most 128
// visible ASCII characters, none of them a quote or a backslash that would need escaping.
final _keyShape = RegExp(r'^[\x21\x23-\x5B\x5D-\x7E]{1,128}$');

// A credential that can be sent as `Authorization: Bearer <token>` exactly as it is held: one
// or more visible ASCII characters. Blank, padded, control and non-ASCII tokens are refused,
// never trimmed into another credential (the token manager stores any string it is given,
// and a CR or LF in a header value would split it).
final _bearerToken = RegExp(r'^[\x21-\x7e]+$');
final _bearerHeader = RegExp(r'^Bearer [\x21-\x7e]+$');

const _albumsPath = '/api/photos/v1/albums';
const _maxPageSize = 200;
const _maxAssets = 500;

/// A request that was not sent because the deadline its caller gave it had passed when it
/// was about to leave. Nothing reached the server.
final class RequestPastDeadline implements Exception {
  /// The request was held back.
  const RequestPastDeadline();

  @override
  String toString() => 'RequestPastDeadline';
}

/// The deadline of the one request a call is sending, carried to the transport that sends it.
///
/// It is request-local: it lives in the zone of the call that set it ([run]), not on any
/// client, guard or transport, so overlapping calls with different deadlines never see each
/// other's. A transport that reads [current] decides whether the request may still leave
/// with [isPast], once, with no await between that look and the send; a deadline that cannot
/// be read is the transport's own failure, and nothing is sent. It gates the dispatch only:
/// the answer of a request that was sent in time is never discarded for being late.
abstract final class RequestDeadline {
  static const Symbol _key = #stubeRequestDeadline;

  /// Runs [body] with [pastDeadline] as the deadline of every request it sends.
  static T run<T>(bool Function() pastDeadline, T Function() body) =>
      Zone.current.fork(zoneValues: {_key: pastDeadline}).run(body);

  /// The deadline of the request being sent from here, or null when it has none.
  static bool Function()? get current {
    final value = Zone.current[_key];
    return value is bool Function() ? value : null;
  }

  /// Whether the request being sent from here is past its deadline now. Throws
  /// [http.ClientException] when the deadline cannot be read (nothing is sent), and
  /// [RequestPastDeadline] when it has passed. [deadline] is what [current] answered.
  static void checkBeforeSend(bool Function()? deadline) {
    if (deadline == null) return;
    final bool past;
    try {
      past = deadline();
    } on Object {
      throw http.ClientException('the deadline could not be read');
    }
    if (past) throw const RequestPastDeadline();
  }
}

/// An answer of the Photos album routes that is not what `stube-photos` documents: a body
/// that is not JSON or not the documented shape, a status other than the route's success status, a page whose
/// `next_cursor` key is missing, or an add whose answer is not exactly a partition of the
/// assets asked for. It holds no text of the answer.
final class PhotosAlbumsMalformed implements Exception {
  /// A malformed answer.
  const PhotosAlbumsMalformed();

  @override
  String toString() => 'PhotosAlbumsMalformed';
}

/// One album of the caller's list.
final class OwnedAlbum {
  /// An album.
  const OwnedAlbum({
    required this.id,
    required this.title,
    required this.role,
    required this.shared,
  });

  /// The global id, `stube:photos:album:<uuid>`.
  final String id;

  /// The title.
  final String title;

  /// The caller's role, as the server states it (`owner` today); never interpreted here.
  final String role;

  /// Whether anyone but the owner can see the album.
  final bool shared;
}

/// One page of the caller's own albums.
final class OwnedAlbumsPage {
  /// A page.
  const OwnedAlbumsPage(this.items, this.nextCursor);

  /// The albums of the page, with no id twice.
  final List<OwnedAlbum> items;

  /// The opaque cursor of the next page; null on the last page.
  final String? nextCursor;
}

/// Why an add left an asset out.
enum AlbumAssetSkip {
  /// Missing, in the trash or not viewable by the caller.
  notFound('not-found'),

  /// Viewable but not in the caller's library.
  forbidden('forbidden'),

  /// The album already holds it.
  alreadyPresent('already-present');

  const AlbumAssetSkip(this.wire);

  /// The server's word for it.
  final String wire;
}

/// What an add did: a partition of exactly the assets asked for, each in `added` or in
/// `skipped`, none in both.
final class AlbumAssetsAdded {
  /// An outcome.
  const AlbumAssetsAdded(this.added, this.skipped);

  /// The assets that joined the album.
  final Set<String> added;

  /// The assets left out, with the reason.
  final Map<String, AlbumAssetSkip> skipped;
}

/// The album routes of one signed-in account session: the caller's own albums, page by page,
/// the creation of one and the add of photos. Creation and add go under a key the caller chose,
/// so a replay after a lost answer is the same request to the server.
///
/// Every call sends one request, with these exceptions that `StubeClient` makes on a `401`
/// (and nothing else): the list `GET` refreshes the token and is repeated once with it; the
/// add `POST` refreshes the token but is not repeated, its body stream being spent, so the
/// `401` is thrown. No `409` and no dropped connection is retried, and no redirect is
/// followed. A session that is no longer [isCurrent] sends nothing, and neither does one whose
/// token is not usable as a bearer credential.
///
/// Answers that are not exactly the documented shape throw [PhotosAlbumsMalformed], never a
/// partial result: a page without its `next_cursor` key, a `shared` that is not a bool, or an
/// add whose answer is not a partition of the assets asked for. A problem is a
/// [StubeProblem]; a transport fault is an [http.ClientException].
final class PhotosAlbumsClient {
  PhotosAlbumsClient._(this._client, this._session, this._isCurrent);

  /// A client for [session], over [httpClient] with its token, sending only while
  /// [isCurrent] says this session is the current one. [onAuthenticationFailure] ends the
  /// account after the server confirmed it no longer accepts it, as for every other request of
  /// the session.
  factory PhotosAlbumsClient.forSession(
    AccountSession session, {
    required http.Client httpClient,
    required bool Function() isCurrent,
    required Future<void> Function(AccountSession session)
    onAuthenticationFailure,
  }) => PhotosAlbumsClient._(
    StubeClient(
      baseUrl: session.server.origin,
      httpClient: _NeverAnonymous(httpClient),
      auth: _BearerOnly(
        AccountSessionAuthHandler(
          session,
          isCurrent: isCurrent,
          onAuthenticationFailure: onAuthenticationFailure,
        ),
      ),
    ),
    session,
    isCurrent,
  );

  final StubeClient _client;
  final AccountSession _session;
  final bool Function() _isCurrent;

  /// One page of `GET /api/photos/v1/albums?filter=owned`, or with [shared] of `filter=all`
  /// (the ones shared with the caller too), [limit] albums (1 to 200) after
  /// [cursor], the opaque `next_cursor` of the page before it, sent URL-encoded and never
  /// changed.
  Future<OwnedAlbumsPage> listPage({
    String? cursor,
    int limit = 200,
    bool shared = false,
  }) async {
    if (limit < 1 || limit > _maxPageSize) {
      throw ArgumentError.value(limit, 'limit', 'must be 1 to 200');
    }
    if (cursor != null && cursor.isEmpty) {
      throw ArgumentError.value('empty', 'cursor', 'must not be empty');
    }
    _ready();
    final path = Uri(
      path: _albumsPath,
      queryParameters: {
        'filter': shared ? 'all' : 'owned',
        'limit': '$limit',
        'cursor': ?cursor,
      },
    ).toString();
    final response = await _client.send('GET', path);
    return _page(_ok(response));
  }

  /// `POST /api/photos/v1/albums` under [idempotencyKey], sent once, and the new album's global
  /// id. The same title and key name the same album, so a lost answer makes no second one.
  Future<String> createAlbum(
    String title, {
    required String idempotencyKey,
  }) async {
    if (!_keyShape.hasMatch(idempotencyKey)) {
      throw ArgumentError.value('shape', 'idempotencyKey', 'not a usable key');
    }
    _ready();
    final bytes = utf8.encode(jsonEncode({'title': title}));
    final response = await _client.send(
      'POST',
      _albumsPath,
      headers: {
        'content-type': 'application/json',
        'idempotency-key': '"$idempotencyKey"',
      },
      body: Stream.value(bytes),
      contentLength: bytes.length,
    );
    final body = _ok(response, 201);
    final id = body is Map ? body['id'] : null;
    if (id is! String || !_albumId.hasMatch(id)) {
      throw const PhotosAlbumsMalformed();
    }
    return id;
  }

  /// `POST /api/photos/v1/albums/{id}/assets` with the global [assetIds] (1 to 500, no
  /// duplicate) of the album [albumId] (global), under [idempotencyKey] (1 to 128 visible
  /// ASCII characters without a quote or backslash), sent once. The same arguments give the
  /// same bytes and the same key, so a replay can never meet `422 idempotency-key-reused`.
  ///
  /// With [pastDeadline] the request leaves only while it says `false`, asked once, last,
  /// with no await between the question and the send (see [RequestDeadline]): past it,
  /// nothing is sent and [RequestPastDeadline] is thrown. A request sent in time keeps its
  /// answer, however late.
  Future<AlbumAssetsAdded> addAssets(
    String albumId,
    List<String> assetIds, {
    required String idempotencyKey,
    bool Function()? pastDeadline,
  }) async {
    // The caller's list is theirs to change once this call is made: the one snapshot below
    // is validated, serialized and checked against the answer.
    final asked = List<String>.unmodifiable(assetIds);
    final album = _albumId.firstMatch(albumId);
    if (album == null) {
      throw ArgumentError.value('shape', 'albumId', 'not a global album id');
    }
    if (asked.isEmpty || asked.length > _maxAssets) {
      throw ArgumentError.value(asked.length, 'assetIds', 'must be 1 to 500');
    }
    if (asked.toSet().length != asked.length) {
      throw ArgumentError.value('duplicate', 'assetIds', 'must be distinct');
    }
    if (!asked.every(_assetId.hasMatch)) {
      throw ArgumentError.value('shape', 'assetIds', 'not global asset ids');
    }
    if (!_keyShape.hasMatch(idempotencyKey)) {
      throw ArgumentError.value('shape', 'idempotencyKey', 'not a usable key');
    }
    _ready();
    final bytes = utf8.encode(jsonEncode({'assets': asked}));
    Future<http.Response> post() => _client.send(
      'POST',
      '$_albumsPath/${album.group(1)}/assets',
      headers: {
        'content-type': 'application/json',
        'idempotency-key': '"$idempotencyKey"',
      },
      body: Stream.value(bytes),
      contentLength: bytes.length,
    );
    final response = await (pastDeadline == null
        ? post()
        : RequestDeadline.run(pastDeadline, post));
    return _added(_ok(response), asked);
  }

  // Nothing is sent for a session that is not the run's, or that holds no usable token.
  void _ready() {
    if (!_isCurrent()) throw StateError('account session is no longer active');
    if (!_isBearer(_session.tokens.accessToken)) {
      throw const StubeProblem(
        type: 'urn:stube:problem:unauthenticated',
        title: 'Sign in required',
        status: 401,
      );
    }
  }

  static OwnedAlbumsPage _page(Object? body) {
    if (body is! Map || !body.containsKey('next_cursor')) {
      throw const PhotosAlbumsMalformed();
    }
    final items = body['items'];
    final next = body['next_cursor'];
    if (items is! List || (next != null && (next is! String || next.isEmpty))) {
      throw const PhotosAlbumsMalformed();
    }
    final seen = <String>{};
    final albums = <OwnedAlbum>[];
    for (final item in items) {
      if (item is! Map) throw const PhotosAlbumsMalformed();
      final id = item['id'];
      final title = item['title'];
      final role = item['role'];
      final shared = item['shared'];
      if (id is! String ||
          !_albumId.hasMatch(id) ||
          title is! String ||
          role is! String ||
          shared is! bool ||
          !seen.add(id)) {
        throw const PhotosAlbumsMalformed();
      }
      albums.add(OwnedAlbum(id: id, title: title, role: role, shared: shared));
    }
    return OwnedAlbumsPage(albums, next as String?);
  }

  // The JSON of an [expected] answer; any other 2xx is not what the route documents, any other
  // status is the server's problem.
  static Object? _ok(http.Response response, [int expected = 200]) {
    if (response.statusCode != expected) {
      if (response.statusCode >= 200 && response.statusCode < 300) {
        throw const PhotosAlbumsMalformed();
      }
      throw StubeProblem.fromResponse(response);
    }
    try {
      return jsonDecode(utf8.decode(response.bodyBytes));
    } on FormatException {
      throw const PhotosAlbumsMalformed();
    }
  }

  static AlbumAssetsAdded _added(Object? body, List<String> asked) {
    if (body is! Map) throw const PhotosAlbumsMalformed();
    final added = body['added'];
    final skipped = body['skipped'];
    if (added is! List || skipped is! List) {
      throw const PhotosAlbumsMalformed();
    }
    final wanted = asked.toSet();
    final joined = <String>{};
    for (final id in added) {
      if (id is! String || !wanted.contains(id) || !joined.add(id)) {
        throw const PhotosAlbumsMalformed();
      }
    }
    final left = <String, AlbumAssetSkip>{};
    for (final entry in skipped) {
      if (entry is! Map) throw const PhotosAlbumsMalformed();
      final id = entry['id'];
      final reason = entry['reason'];
      final known = AlbumAssetSkip.values
          .where((r) => r.wire == reason)
          .firstOrNull;
      if (id is! String ||
          known == null ||
          !wanted.contains(id) ||
          !joined.add(id)) {
        throw const PhotosAlbumsMalformed();
      }
      left[id] = known;
    }
    if (joined.length != wanted.length) throw const PhotosAlbumsMalformed();
    return AlbumAssetsAdded(Set.unmodifiable(added.cast<String>()), left);
  }
}

bool _isBearer(String? token) => token != null && _bearerToken.hasMatch(token);

// The handler of the session, giving a token only when it is usable as a bearer credential.
final class _BearerOnly implements AuthHandler {
  const _BearerOnly(this._inner);

  final AuthHandler _inner;

  @override
  String? get accessToken {
    final token = _inner.accessToken;
    return _isBearer(token) ? token : null;
  }

  @override
  Future<String?> refresh() async {
    final token = await _inner.refresh();
    return _isBearer(token) ? token : null;
  }

  @override
  Future<void> startStepUp() => _inner.startStepUp();

  @override
  Future<void> signOut() => _inner.signOut();
}

// A request that carries no well formed bearer token is never handed to the transport.
final class _NeverAnonymous extends http.BaseClient {
  _NeverAnonymous(this._inner);

  final http.Client _inner;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    final authorization = request.headers['authorization'];
    if (authorization == null || !_bearerHeader.hasMatch(authorization)) {
      throw http.ClientException('no credentials');
    }
    // The last look before the transport: no await between it and the send.
    RequestDeadline.checkBeforeSend(RequestDeadline.current);
    return _inner.send(request);
  }

  @override
  void close() => _inner.close();
}
