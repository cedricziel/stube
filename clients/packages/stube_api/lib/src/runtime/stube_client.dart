import 'dart:async';
import 'dart:convert';
import 'dart:math';

import 'package:http/http.dart' as http;

import 'stube_problem.dart';

/// Refreshes access tokens and reacts to authentication failures.
///
/// `stube_core`'s `TokenManager` implements this; the runtime only needs the
/// four operations, so `stube_api` stays independent of it.
abstract interface class AuthHandler {
  /// The access token to send with the next request, if any.
  String? get accessToken;

  /// Refreshes once and returns the new access token, or null when the
  /// account has to sign in again.
  Future<String?> refresh();

  /// Starts the browser step-up flow (`max_age=0`).
  Future<void> startStepUp();

  /// Ends the session after authentication failed twice.
  Future<void> signOut();
}

/// The HTTP runtime behind the generated operations.
///
/// Every call sends the bearer token when one is configured. Mutations carry an
/// `Idempotency-Key` (quoted, per RFC 9651) and retry once with the same key and the
/// same encoded body after a dropped connection or a `409` conflict. A token is never
/// sent over plain `http://` to a host other than loopback.
class StubeClient {
  /// A client for [baseUrl], optionally over [httpClient] (tests) and with
  /// [bearerToken] called for each request.
  StubeClient({
    required this.baseUrl,
    http.Client? httpClient,
    this.bearerToken,
    this.defaultAbortTrigger,
    this.auth,
  }) : _http = httpClient ?? http.Client(),
       _mutationKey = null,
       _mutationUse = null,
       _retryConflict = true;

  StubeClient._(
    this._http,
    this._mutationKey,
    this._mutationUse,
    this._retryConflict, {
    required this.baseUrl,
    this.bearerToken,
    this.defaultAbortTrigger,
    this.auth,
  });

  /// The server's base URL, without a trailing slash requirement.
  final Uri baseUrl;

  /// The bearer token to send, when it returns one.
  final String? Function()? bearerToken;

  /// Refreshes the access token on a 401 `unauthenticated` and reacts to
  /// `step-up-required`; when set, it supplies the bearer token.
  final AuthHandler? auth;

  /// Cancels requests without a more specific per-operation trigger.
  final Future<void>? defaultAbortTrigger;

  final http.Client _http;
  final String? _mutationKey;
  final _MutationUse? _mutationUse;
  final bool _retryConflict;

  /// A client for one generated or API JSON mutation with [key] as its
  /// `Idempotency-Key`.
  ///
  /// The returned client shares this client's [baseUrl], transport, [bearerToken],
  /// [auth] and [defaultAbortTrigger], quotes [key], and keeps it across the write's
  /// retries. A `409` conflict is retried once with the same key unless
  /// [retryConflict] is false. It allows one `post`, `put`, `patch` or `delete`; a
  /// second write or an explicit `idempotencyKey` throws before any request. A `GET`
  /// does not consume the key. [send] is a separate raw streaming method that does not
  /// use the key, so raw writes on this client throw before transport. This client
  /// keeps no key of its own.
  StubeClient forMutation(String key, {bool retryConflict = true}) =>
      StubeClient._(
        _http,
        key,
        _MutationUse(),
        retryConflict,
        baseUrl: baseUrl,
        bearerToken: bearerToken,
        defaultAbortTrigger: defaultAbortTrigger,
        auth: auth,
      );

  /// A client whose requests share this client's transport, session, auth and mutation
  /// restrictions, and are aborted when either [abortTrigger] or this client's
  /// [defaultAbortTrigger] completes. A call's explicit [abortTrigger] still overrides this
  /// combined default, as it does on any client.
  StubeClient withAbortTrigger(Future<void> abortTrigger) => StubeClient._(
    _http,
    _mutationKey,
    _mutationUse,
    _retryConflict,
    baseUrl: baseUrl,
    bearerToken: bearerToken,
    defaultAbortTrigger: _combineAbortTriggers(
      defaultAbortTrigger,
      abortTrigger,
    ),
    auth: auth,
  );

  static Future<void>? _combineAbortTriggers(
    Future<void>? first,
    Future<void>? second,
  ) {
    if (first == null) return second;
    if (second == null) return first;
    return Future.any<void>([first, second]);
  }

  /// `GET`, decoded by [decode]. Completing [abortTrigger] before the response arrives closes the
  /// connection and throws [http.RequestAbortedException].
  Future<T> get<T>(
    String path, {
    Map<String, Object?>? query,
    T Function(Object? json)? decode,
    Future<void>? abortTrigger,
  }) => _request(
    'GET',
    path,
    query: query,
    decode: decode,
    abortTrigger: abortTrigger,
  );

  /// `GET` with a successful response body exposed as bytes.
  Future<Stream<List<int>>> getStream(
    String path, {
    Map<String, Object?>? query,
    Future<void>? abortTrigger,
  }) => _request(
    'GET',
    path,
    query: query,
    streamResponse: true,
    abortTrigger: abortTrigger,
  );

  /// `POST` with [body], retrying once with the same key.
  Future<T> post<T>(
    String path, {
    Object? body,
    Map<String, Object?>? query,
    String? ifMatch,
    String? idempotencyKey,
    T Function(Object? json)? decode,
  }) => _request(
    'POST',
    path,
    body: body,
    query: query,
    ifMatch: ifMatch,
    idempotencyKey: idempotencyKey,
    decode: decode,
  );

  /// `PUT` with [body], retrying once with the same key.
  Future<T> put<T>(
    String path, {
    Object? body,
    Map<String, Object?>? query,
    String? ifMatch,
    String? idempotencyKey,
    T Function(Object? json)? decode,
  }) => _request(
    'PUT',
    path,
    body: body,
    query: query,
    ifMatch: ifMatch,
    idempotencyKey: idempotencyKey,
    decode: decode,
  );

  /// `PATCH` with [body], retrying once with the same key.
  Future<T> patch<T>(
    String path, {
    Object? body,
    Map<String, Object?>? query,
    String? ifMatch,
    String? idempotencyKey,
    T Function(Object? json)? decode,
  }) => _request(
    'PATCH',
    path,
    body: body,
    query: query,
    ifMatch: ifMatch,
    idempotencyKey: idempotencyKey,
    decode: decode,
  );

  /// `DELETE`, retrying once with the same key.
  Future<T> delete<T>(
    String path, {
    Object? body,
    Map<String, Object?>? query,
    String? ifMatch,
    String? idempotencyKey,
    T Function(Object? json)? decode,
  }) => _request(
    'DELETE',
    path,
    body: body,
    query: query,
    ifMatch: ifMatch,
    idempotencyKey: idempotencyKey,
    decode: decode,
  );

  /// Every item of a `{items, next_cursor}` collection, following the cursor.
  Stream<T> pages<T>(
    String path, {
    Map<String, Object?>? query,
    required T Function(Object? json) item,
  }) async* {
    final requested = <String>{};
    var cursor = query?['cursor'] as String?;
    if (cursor != null) {
      requested.add(cursor);
    }
    do {
      final page = await get<Map<String, dynamic>>(
        path,
        query: {...?query, 'cursor': ?cursor},
        decode: _asMap,
      );
      final items = page['items'];
      if (items is List) {
        for (final value in items) {
          yield item(value);
        }
      }
      final next = page['next_cursor'];
      cursor = next is String ? next : null;
      if (cursor != null && !requested.add(cursor)) {
        throw FormatException('pagination cursor did not advance: $cursor');
      }
    } while (cursor != null);
  }

  /// One authenticated request for a transport that reads the answer itself, such as the
  /// resumable upload: [body] is streamed as is, and the response is returned buffered.
  ///
  /// [path] must be a server path with one leading `/`; one that names another origin, such
  /// as a server-supplied absolute `Location`, throws [ArgumentError] before any request, as
  /// does a caller header that the client or the transport owns: `authorization`, `cookie`,
  /// `host` and the framing headers `content-length`, `transfer-encoding`, `connection`,
  /// `expect`, `te` and `upgrade`. [contentLength] is the only way to frame a [body]; a
  /// source that ends short of it or runs past it fails the request. The bearer token comes
  /// from the [AuthHandler] or [bearerToken] and is never sent over plain `http://` to a
  /// host other than loopback.
  ///
  /// Unlike the other methods this one sends exactly one request per attempt: it follows
  /// no redirects, adds no `Idempotency-Key` (pass one in [headers] to use it), and retries
  /// neither a `409` nor a dropped connection, which is rethrown. Every status, including
  /// `3xx`, `4xx` and `5xx`, is returned as the [http.Response] so the caller can read
  /// `Location`, `Upload-Offset` and a `409` itself; no [StubeProblem] is thrown for them.
  ///
  /// [body] is read lazily: the transport listens to it only once the connection is open,
  /// and stops reading while the socket is full, so a large source is never buffered here
  /// and one whose connection fails is never opened. An error from the source fails the
  /// request. Completing [abortTrigger] before the response arrives closes the connection,
  /// cancels the source and throws [http.RequestAbortedException]. (On the web neither
  /// holds in full: the browser client reads the whole [body] into memory before it opens
  /// the connection, and with redirects off it does not return a `3xx`; the browser rejects
  /// it and the request fails with an [http.ClientException].)
  ///
  /// The exception is a `401` when [auth] is set. `step-up-required` starts the step-up
  /// flow and throws the problem. `unauthenticated` refreshes the token: without a [body]
  /// the request is repeated once with it, with a [body] the stream is spent, so the problem
  /// is thrown and the caller resumes (for an upload, through `HEAD`). A second `401` after
  /// a refresh signs out and throws.
  Future<http.Response> send(
    String method,
    String path, {
    Map<String, String> headers = const {},
    Stream<List<int>>? body,
    int? contentLength,
    Future<void>? abortTrigger,
  }) async {
    if (_mutationKey != null && !_readMethods.contains(method.toUpperCase())) {
      throw UnsupportedError('a mutation client does not support raw writes');
    }
    abortTrigger ??= defaultAbortTrigger;
    final uri = _sameOriginUri(path);
    for (final name in headers.keys) {
      if (_reservedHeaders.contains(name.toLowerCase())) {
        throw ArgumentError.value(
          name,
          'headers',
          'the client sets this header itself',
        );
      }
    }
    var token = _token();
    var refreshed = false;
    while (true) {
      _checkTransport(uri, token);
      final request =
          _sendRequest(method, uri, body, contentLength, abortTrigger)
            ..followRedirects = false
            ..maxRedirects = 0
            ..headers.addAll(headers);
      if (token != null) {
        request.headers['authorization'] = 'Bearer $token';
      }
      final response = await http.Response.fromStream(
        await _http.send(request),
      );
      if (response.statusCode != 401 || auth == null) {
        return response;
      }
      final problem = StubeProblem.fromResponse(response);
      if (problem.type == 'urn:stube:problem:step-up-required') {
        await auth!.startStepUp();
        throw problem;
      }
      if (problem.type != 'urn:stube:problem:unauthenticated') {
        throw problem;
      }
      if (refreshed) {
        await auth!.signOut();
        throw problem;
      }
      final fresh = await auth!.refresh();
      if (fresh == null || body != null) {
        throw problem;
      }
      token = fresh;
      refreshed = true;
    }
  }

  static const _reservedHeaders = {
    'authorization',
    'cookie',
    'host',
    'content-length',
    'transfer-encoding',
    'connection',
    'expect',
    'te',
    'upgrade',
  };

  static const _readMethods = {'GET', 'HEAD', 'OPTIONS', 'TRACE'};

  static http.BaseRequest _sendRequest(
    String method,
    Uri uri,
    Stream<List<int>>? body,
    int? contentLength,
    Future<void>? abortTrigger,
  ) {
    if (body != null) {
      return _LazyBodyRequest(method, uri, body, contentLength, abortTrigger);
    }
    if (abortTrigger != null) {
      return http.AbortableRequest(method, uri, abortTrigger: abortTrigger);
    }
    return http.Request(method, uri);
  }

  /// [path] resolved against [baseUrl], which it may not leave.
  Uri _sameOriginUri(String path) {
    if (!path.startsWith('/') || path.startsWith('//')) {
      throw ArgumentError.value(
        path,
        'path',
        'must be a server path with one leading slash',
      );
    }
    final uri = _uri(path, null);
    if (uri.scheme != baseUrl.scheme ||
        uri.host != baseUrl.host ||
        uri.port != baseUrl.port) {
      throw ArgumentError.value(path, 'path', 'leaves the server origin');
    }
    return uri;
  }

  /// An externally tagged payload is exactly one capitalized key; an injected `etag`
  /// would break its single-key decoder.
  static bool _acceptsEtag(Map<String, dynamic> json) =>
      json.length != 1 || !RegExp('^[A-Z]').hasMatch(json.keys.single);

  static void _checkTransport(Uri uri, String? token) {
    if (token == null || uri.scheme == 'https') {
      return;
    }
    const loopback = {'localhost', '127.0.0.1', '::1'};
    if (!loopback.contains(uri.host)) {
      throw StateError(
        'refusing to send a bearer token over ${uri.scheme}:// to ${uri.host}',
      );
    }
  }

  Future<T> _request<T>(
    String method,
    String path, {
    Map<String, Object?>? query,
    Object? body,
    String? ifMatch,
    String? idempotencyKey,
    T Function(Object? json)? decode,
    bool streamResponse = false,
    Future<void>? abortTrigger,
  }) async {
    abortTrigger ??= defaultAbortTrigger;
    final uri = _uri(path, query);
    final unsafe = method != 'GET';
    final fixedKey = _mutationKey;
    if (unsafe && fixedKey != null) {
      if (idempotencyKey != null) {
        throw ArgumentError.value(
          idempotencyKey,
          'idempotencyKey',
          'a mutation client already sets the idempotency key',
        );
      }
      final mutationUse = _mutationUse!;
      if (mutationUse.used) {
        throw StateError('this mutation client has already made a write');
      }
      mutationUse.used = true;
    }
    // One key for the whole call, so a retry after a refresh is the same
    // request to the server.
    final key = unsafe ? _quoted(idempotencyKey ?? fixedKey ?? _uuid4()) : null;
    final encodedBody = body == null ? null : jsonEncode(body);
    var token = _token();
    var transportRetried = false;
    var refreshed = false;
    while (true) {
      _checkTransport(uri, token);
      final request = abortTrigger == null
          ? http.Request(method, uri)
          : http.AbortableRequest(method, uri, abortTrigger: abortTrigger);
      if (token != null) {
        request.headers['authorization'] = 'Bearer $token';
      }
      if (key != null) {
        request.headers['idempotency-key'] = key;
      }
      if (ifMatch != null) {
        request.headers['if-match'] = ifMatch;
      }
      if (encodedBody != null) {
        request.headers['content-type'] = 'application/json';
        request.body = encodedBody;
      }
      try {
        final response = await _http.send(request);
        if (response.statusCode == 409 &&
            unsafe &&
            !transportRetried &&
            _retryConflict) {
          await response.stream.drain<void>();
          transportRetried = true;
          continue;
        }
        if (response.statusCode == 401 && auth != null) {
          final buffered = await http.Response.fromStream(response);
          final problem = StubeProblem.fromResponse(buffered);
          if (problem.type == 'urn:stube:problem:step-up-required') {
            await auth!.startStepUp();
            throw problem;
          }
          if (problem.type == 'urn:stube:problem:unauthenticated') {
            if (refreshed) {
              await auth!.signOut();
              throw problem;
            }
            final fresh = await auth!.refresh();
            if (fresh == null) {
              throw problem;
            }
            // Repeat the same request, with the same Idempotency-Key.
            token = fresh;
            refreshed = true;
            continue;
          }
          throw problem;
        }
        if (response.statusCode < 200 || response.statusCode >= 300) {
          throw StubeProblem.fromResponse(
            await http.Response.fromStream(response),
          );
        }
        if (streamResponse) {
          return response.stream as T;
        }
        final buffered = await http.Response.fromStream(response);
        final etag = buffered.headers['etag'];
        Object? decoded;
        if (buffered.bodyBytes.isNotEmpty) {
          decoded = jsonDecode(utf8.decode(buffered.bodyBytes));
          if (etag != null &&
              decoded is Map<String, dynamic> &&
              _acceptsEtag(decoded)) {
            decoded['etag'] = etag;
          }
        }
        if (decode != null) {
          return decode(decoded);
        }
        if (decoded == null) {
          return null as T;
        }
        return decoded as T;
      } on http.RequestAbortedException {
        rethrow;
      } on http.ClientException {
        if (unsafe && !transportRetried) {
          transportRetried = true;
          continue;
        }
        rethrow;
      }
    }
  }

  /// The token to send: the handler's, else the plain callback's.
  String? _token() => auth?.accessToken ?? bearerToken?.call();

  Uri _uri(String path, Map<String, Object?>? query) {
    final base = baseUrl.toString().replaceAll(RegExp(r'/+$'), '');
    final joined = path.startsWith('/') ? '$base$path' : '$base/$path';
    final uri = Uri.parse(joined);
    // A value is one string, or several that repeat the parameter.
    final parameters = <String, Object>{
      for (final entry in (query ?? const <String, Object?>{}).entries)
        entry.key: ?entry.value,
    };
    if (parameters.isEmpty) {
      return uri;
    }
    return uri.replace(
      queryParameters: {...uri.queryParameters, ...parameters},
    );
  }

  Map<String, dynamic> _asMap(Object? json) {
    if (json is Map<String, dynamic>) {
      return json;
    }
    if (json is Map) {
      return json.map((key, value) => MapEntry(key.toString(), value));
    }
    throw const FormatException('expected a JSON object');
  }

  static String _quoted(String key) {
    final escaped = key.replaceAll(r'\', r'\\').replaceAll('"', r'\"');
    return '"$escaped"';
  }

  static String _uuid4() {
    final random = Random.secure();
    final bytes = List<int>.generate(16, (_) => random.nextInt(256));
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    final hex = bytes
        .map((byte) => byte.toRadixString(16).padLeft(2, '0'))
        .join();
    return '${hex.substring(0, 8)}-${hex.substring(8, 12)}-'
        '${hex.substring(12, 16)}-${hex.substring(16, 20)}-${hex.substring(20)}';
  }
}

class _MutationUse {
  bool used = false;
}

/// A request whose [body] is handed to the transport as is: nothing reads it until the
/// transport has opened the connection and listens, which gives it the socket's backpressure.
class _LazyBodyRequest extends http.BaseRequest with http.Abortable {
  _LazyBodyRequest(
    super.method,
    super.url,
    this._body,
    int? contentLength,
    this.abortTrigger,
  ) {
    this.contentLength = contentLength;
  }

  final Stream<List<int>> _body;

  @override
  final Future<void>? abortTrigger;

  @override
  http.ByteStream finalize() {
    super.finalize();
    return http.ByteStream(_body);
  }
}
