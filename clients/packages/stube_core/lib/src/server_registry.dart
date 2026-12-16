import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:http/http.dart' as http;

import 'discovery_fetch.dart';
import 'openid_metadata.dart';
import 'server.dart';
import 'server_info.dart';
import 'server_storage.dart';

/// The outcome of adding a server.
sealed class AddServerResult {
  const AddServerResult();
}

/// The server was fetched, validated and stored.
final class ServerAdded extends AddServerResult {
  /// Creates a result for the stored [server].
  const ServerAdded(this.server);

  /// The server the app now knows.
  final Server server;
}

/// The server reports another `public_url` and the person has to confirm it.
///
/// Nothing is stored while the prompt is open: a switch discards everything
/// fetched from the entered origin and fetches it again from [publicUrl].
final class ServerSwitchRequired extends AddServerResult {
  /// Creates a prompt for [publicUrl], reached through [enteredOrigin].
  const ServerSwitchRequired({
    required this.publicUrl,
    required this.name,
    required this.enteredOrigin,
  });

  /// The origin the server reports as its public URL.
  final Uri publicUrl;

  /// The server's name, from the discovery document.
  final String name;

  /// The origin the person entered.
  final Uri enteredOrigin;
}

/// Why a server could not be added.
enum AddServerProblem {
  /// The origin is not `https` and is not an allowed debug address.
  httpsRequired,

  /// The origin did not answer `/.well-known/stube` with a Stube document.
  notAStubeServer,

  /// The discovery or OpenID configuration cannot be trusted.
  signInConfigurationInvalid,

  /// The origin could not be reached, or took too long.
  unreachable,

  /// The server answered and was valid, but the server list could not be written, so it was not
  /// kept.
  storageFailed,
}

/// The server was refused and nothing was stored.
final class AddServerRejected extends AddServerResult {
  /// Creates a refusal with the [problem] and its user-facing [message].
  const AddServerRejected(this.problem, this.message, {this.origin});

  /// The reason the server was refused.
  final AddServerProblem problem;

  /// The server that could not be saved: scheme, host and port only, never what was typed.
  /// Set for [AddServerProblem.storageFailed]; null otherwise.
  final Uri? origin;

  /// A message the app can show to the person.
  final String message;
}

const _httpsRequired = 'This server needs HTTPS';
const _notSaved = 'The server could not be saved on this phone';
const _notAStubeServer = 'No Stube server found at this address';
const _invalidSignIn = "This server's sign-in configuration is invalid";
const _unreachable = 'Could not reach this server';
const _discoveryPath = '/.well-known/stube';
const _timeout = Duration(seconds: 15);

/// Discovery documents and OpenID configurations are small; anything larger is
/// not one of ours and is not buffered into memory.
const _maxDocumentBytes = 256 * 1024;

/// The servers the person added, by origin.
///
/// Adding a server fetches its discovery document and the OpenID configuration
/// it links. Release builds accept only `https` origins; [ServerRegistry.debug]
/// also accepts `http` on loopback and the Android emulator host for the
/// throwaway test server. A discovery document whose `public_url` differs from
/// the entered origin yields [ServerSwitchRequired]; only [confirmSwitch]
/// stores the server, from `public_url`.
class ServerRegistry {
  /// The registry used by release builds: `https` only.
  ServerRegistry.release({
    required http.Client httpClient,
    ServerStorage? storage,
    DateTime Function()? clock,
  }) : this._(
         httpClient,
         storage ?? InMemoryServerStorage(),
         clock ?? DateTime.now,
         false,
       );

  /// The registry used by debug builds: plain `http` on loopback and `10.0.2.2`.
  ServerRegistry.debug({
    required http.Client httpClient,
    ServerStorage? storage,
    DateTime Function()? clock,
  }) : this._(
         httpClient,
         storage ?? InMemoryServerStorage(),
         clock ?? DateTime.now,
         true,
       );

  ServerRegistry._(
    this._http,
    this._storage,
    this._clock,
    this._allowInsecureOrigins,
  );

  static const _insecureHosts = {'localhost', '127.0.0.1', '::1', '10.0.2.2'};

  final http.Client _http;
  final ServerStorage _storage;
  final DateTime Function() _clock;
  final bool _allowInsecureOrigins;
  final List<Server> _servers = [];
  Future<void>? _loaded;

  /// The added servers, oldest first.
  List<Server> get servers => List.unmodifiable(_servers);

  /// Reads the stored servers; [add] and [confirmSwitch] do this themselves.
  ///
  /// A stored server whose metadata no longer belongs to it keeps its discovery
  /// document and loses the metadata, so the next [add] fetches it again.
  Future<void> load() => _loaded ??= _load();

  Future<void> _load() async {
    final stored = await _storage.load();
    _servers
      ..clear()
      ..addAll(stored.map(_restored));
  }

  /// Adds the server at [input], a URL or bare host.
  ///
  /// A missing scheme defaults to `https`, and an invitation link adds its
  /// origin. Adding a server that is already stored and whose metadata is still
  /// fresh makes no request.
  Future<AddServerResult> add(String input) => _guarded(() async {
    final origin = _origin(input);
    if (origin == null) {
      return const AddServerRejected(
        AddServerProblem.notAStubeServer,
        _notAStubeServer,
      );
    }
    final problem = _originProblem(origin);
    if (problem != null) {
      return AddServerRejected(problem, _httpsRequired);
    }
    await load();
    final known = _servers.where((server) => server.origin == origin);
    if (known.isNotEmpty && known.first.metadataIsFresh(_clock())) {
      return ServerAdded(known.first);
    }
    final info = await _discovery(origin);
    final publicUrl = info.publicUrl;
    if (publicUrl != null) {
      // `https://home.example.org@evil.example` would be shown verbatim while
      // the app talks to `evil.example`; only a plain http(s) origin is a
      // usable public URL.
      if (!_isHttpUrl(publicUrl)) {
        throw const _AddServerFailure(
          AddServerProblem.signInConfigurationInvalid,
          _invalidSignIn,
        );
      }
      final publicOrigin = _normalized(publicUrl);
      if (publicOrigin != origin) {
        return ServerSwitchRequired(
          publicUrl: publicOrigin,
          name: info.name,
          enteredOrigin: origin,
        );
      }
    }
    return _accept(origin, info);
  });

  /// The registry's origin normalization: scheme and host lowercased, no path, query or userinfo.
  static Uri normalizedOrigin(Uri url) => _normalized(url);

  /// An unmodifiable deep copy of capability members, copied iteratively (never by recursion).
  static Map<String, Map<String, Object?>> frozenCapabilities(
    Map<String, Map<String, Object?>> source,
  ) => Map.unmodifiable({
    for (final e in source.entries)
      e.key: _frozen(e.value)! as Map<String, Object?>,
  });

  /// Fetches the discovery document of the stored server for [key], read-only.
  ///
  /// Never calls [add] or [confirmSwitch], writes nothing and requests no OpenID configuration.
  /// One 15 s timer, owned here, bounds the headers of every status and the body of a 2xx; a
  /// non-2xx ends at its headers and its body is never read. [abandoned] is input only: the
  /// request is aborted through a private trigger that only this fetch completes. The result
  /// settles exactly once; the caller records the returned `retryAt`, this method records nothing.
  Future<DiscoveryFetch> fetchDiscovery(
    Uri key, {
    required bool Function() isCurrent,
    required Server? Function() storedNow,
    required Future<void> abandoned,
  }) {
    bool matches(Server? stored) =>
        stored != null && _normalized(stored.origin) == _normalized(key);
    final first = storedNow();
    if (first == null || !matches(first)) {
      return Future.value(
        const DiscoveryFetchFailed(DiscoveryFailureReason.storedServerChanged),
      );
    }
    final done = Completer<DiscoveryFetch>();
    final abort = Completer<void>();
    StreamSubscription<List<int>>? body;
    var isAbandoned = false;
    Timer? deadline;

    void settle(DiscoveryFetch result, {bool abortNow = false}) {
      if (done.isCompleted) {
        return;
      }
      deadline?.cancel();
      done.complete(result);
      if (body != null) {
        // Cancelling stops event delivery at once; a cleanup failure is not ours to report.
        unawaited(body!.cancel().then<void>((_) {}, onError: (Object _) {}));
      }
      if (abortNow && !abort.isCompleted) {
        abort.complete();
      }
    }

    DiscoveryFetch failure(DiscoveryFailureReason reason, [DateTime? at]) =>
        isAbandoned
        ? DiscoveryFetchSuperseded(at)
        : DiscoveryFetchFailed(reason, retryAt: at);

    // A transport error on a round that is no longer current must not read as unreachable.
    DiscoveryFetch transportFailure() => isAbandoned || !isCurrent()
        ? const DiscoveryFetchSuperseded(null)
        : const DiscoveryFetchFailed(DiscoveryFailureReason.unreachable);

    final request =
        http.AbortableRequest(
            'GET',
            _normalized(first.origin).resolve(_discoveryPath),
            abortTrigger: abort.future,
          )
          ..followRedirects = false
          ..headers['accept'] = 'application/json';

    void onHeaders(http.StreamedResponse response) {
      if (done.isCompleted) {
        return;
      }
      final status = response.statusCode;
      final retryAt = status == 429 || status == 503
          ? _retryAt(response.headers['retry-after'])
          : null;
      if (isAbandoned || !isCurrent()) {
        settle(DiscoveryFetchSuperseded(retryAt), abortNow: true);
        return;
      }
      if (status < 200 || status >= 300) {
        settle(
          _classified(status, response.headers['location'], first, retryAt),
          abortNow: true,
        );
        return;
      }
      final bytes = BytesBuilder(copy: false);
      body = response.stream.listen(
        (chunk) {
          if (done.isCompleted || isAbandoned || !isCurrent()) {
            settle(const DiscoveryFetchSuperseded(null), abortNow: true);
            return;
          }
          bytes.add(chunk);
          if (bytes.length > _maxDocumentBytes) {
            settle(
              const DiscoveryFetchFailed(
                DiscoveryFailureReason.notAStubeDocument,
              ),
              abortNow: true,
            );
          }
        },
        onError: (Object _) => settle(transportFailure(), abortNow: true),
        onDone: () {
          if (done.isCompleted) {
            return;
          }
          if (isAbandoned || !isCurrent()) {
            settle(const DiscoveryFetchSuperseded(null));
          } else {
            settle(
              _compared(
                bytes.takeBytes(),
                first,
                isCurrent,
                storedNow,
                matches,
              ),
            );
          }
        },
        cancelOnError: true,
      );
    }

    deadline = Timer(_timeout, () {
      settle(failure(DiscoveryFailureReason.unreachable), abortNow: true);
    });
    unawaited(
      abandoned.then((_) {
        isAbandoned = true;
        if (body != null) {
          settle(const DiscoveryFetchSuperseded(null), abortNow: true);
        }
      }, onError: (Object _) {}),
    );
    // `Future.sync` turns a send that throws before it returns a future into the same failure.
    unawaited(
      Future<http.StreamedResponse>.sync(() => _http.send(request)).then(
        onHeaders,
        onError: (Object _) => settle(transportFailure(), abortNow: true),
      ),
    );
    return done.future;
  }

  /// The failure for a non-2xx [status]; its body is never read.
  DiscoveryFetch _classified(
    int status,
    String? location,
    Server stored,
    DateTime? retryAt,
  ) {
    if (status >= 300 && status < 400) {
      final target = location == null ? null : Uri.tryParse(location);
      final other = target == null
          ? null
          : _normalized(stored.origin.resolveUri(target));
      return DiscoveryFetchFailed(
        other != null && other != _normalized(stored.origin)
            ? DiscoveryFailureReason.serverIdentityChanged
            : DiscoveryFailureReason.redirected,
      );
    }
    return switch (status) {
      429 || 503 => DiscoveryFetchFailed(
        DiscoveryFailureReason.rateLimited,
        retryAt: retryAt,
      ),
      404 || 410 => const DiscoveryFetchFailed(
        DiscoveryFailureReason.notAStubeDocument,
      ),
      408 ||
      >= 500 => const DiscoveryFetchFailed(DiscoveryFailureReason.unreachable),
      _ => const DiscoveryFetchFailed(DiscoveryFailureReason.unexpectedStatus),
    };
  }

  /// Parses a fully read 2xx body and compares it with the stored server read now.
  DiscoveryFetch _compared(
    List<int> bytes,
    Server first,
    bool Function() isCurrent,
    Server? Function() storedNow,
    bool Function(Server?) matches,
  ) {
    const notDocument = DiscoveryFetchFailed(
      DiscoveryFailureReason.notAStubeDocument,
    );
    final Map<String, dynamic> json;
    final ServerInfo info;
    try {
      final decoded = jsonDecode(utf8.decode(bytes));
      if (decoded is! Map) {
        return notDocument;
      }
      json = {for (final e in decoded.entries) e.key.toString(): e.value};
      info = ServerInfo.fromJson(json);
    } on FormatException {
      return notDocument;
    } on TypeError {
      return notDocument;
    }
    if (!isCurrent()) {
      return const DiscoveryFetchSuperseded(null);
    }
    final stored = storedNow();
    if (stored == null || !matches(stored)) {
      return const DiscoveryFetchFailed(
        DiscoveryFailureReason.storedServerChanged,
      );
    }
    final origin = _normalized(stored.origin);
    final publicUrl = info.publicUrl;
    final storedLink = stored.info.links['openid-configuration'];
    final newLink = info.links['openid-configuration'];
    final sameOrigin = publicUrl == null
        ? stored.info.publicUrl == null
        : _isHttpUrl(publicUrl) && _normalized(publicUrl) == origin;
    final sameLink =
        newLink != null &&
        _isHttpUrl(newLink) &&
        _normalized(newLink) == origin &&
        (storedLink == null ||
            (newLink.path == storedLink.path &&
                newLink.hasQuery == storedLink.hasQuery &&
                newLink.query == storedLink.query &&
                newLink.hasFragment == storedLink.hasFragment &&
                newLink.fragment == storedLink.fragment));
    if (!sameOrigin || !sameLink) {
      return const DiscoveryFetchFailed(
        DiscoveryFailureReason.serverIdentityChanged,
      );
    }
    return DiscoveryFetched(_capabilities(json));
  }

  static final _capabilityName = RegExp(r'^[a-z][a-z0-9-]*$');
  static const _reserved = {
    'name',
    'version',
    'public_url',
    'modules',
    'links',
  };

  static Map<String, Map<String, Object?>> _capabilities(
    Map<String, dynamic> json,
  ) => Map.unmodifiable({
    for (final e in json.entries)
      if (!_reserved.contains(e.key) &&
          _capabilityName.hasMatch(e.key) &&
          e.value is Map)
        e.key: _frozen(e.value) as Map<String, Object?>,
  });

  /// A deep, unmodifiable copy of [root]. Iterative, with an explicit work stack: a capability
  /// is as deep as the 256 KiB cap allows, which is far deeper than the call stack.
  static Object? _frozen(Object? root) {
    if (root is! Map && root is! List) {
      return root;
    }
    final stack = [_Copy(root!)];
    while (true) {
      final top = stack.last;
      if (top.advance()) {
        final value = top.current;
        if (value is Map || value is List) {
          stack.add(_Copy(value!));
        } else {
          top.put(value);
        }
        continue;
      }
      stack.removeLast();
      if (stack.isEmpty) {
        return top.frozen();
      }
      stack.last.put(top.frozen());
    }
  }

  /// The time a `Retry-After` header names, capped at ten minutes; null when missing or not
  /// delay-seconds or an HTTP date.
  DateTime? _retryAt(String? header) {
    final value = header?.trim();
    if (value == null || value.isEmpty) {
      return null;
    }
    const cap = Duration(minutes: 10);
    final now = _clock();
    final Duration? delay;
    if (RegExp(r'^\d+$').hasMatch(value)) {
      // `delay-seconds` is `1*DIGIT`, so any all-digit value counts, however long: compare it
      // with the cap as digits, before any Duration (or int) could overflow.
      final digits = value.replaceFirst(RegExp(r'^0+(?=\d)'), '');
      delay = digits.length > 9 || int.parse(digits) >= cap.inSeconds
          ? cap
          : Duration(seconds: int.parse(digits));
    } else {
      delay = _httpDate(value, now)?.difference(now);
    }
    if (delay == null) {
      return null;
    }
    final bounded = delay.isNegative
        ? Duration.zero
        : (delay > cap ? cap : delay);
    return now.add(bounded);
  }

  static const _months = [
    'jan', 'feb', 'mar', 'apr', 'may', 'jun',
    'jul', 'aug', 'sep', 'oct', 'nov', 'dec', //
  ];

  /// An HTTP-date in any of the three forms RFC 9110 requires a recipient to accept: IMF-fixdate
  /// (`Thu, 01 Jan 2026 00:02:00 GMT`), RFC 850 (`Thursday, 01-Jan-26 00:02:00 GMT`, two-digit
  /// year) and asctime (`Thu Jan  1 00:02:00 2026`). Null for anything else, and for a date that
  /// does not exist: it must not roll over into a different, later one.
  static DateTime? _httpDate(String value, DateTime now) {
    int? year;
    String? month;
    String? day;
    List<String>? time;
    final imf = RegExp(
      r'^[A-Za-z]{3}, (\d{2}) ([A-Za-z]{3}) (\d{4}) (\d{2}):(\d{2}):(\d{2}) GMT$',
    ).firstMatch(value);
    final rfc850 = RegExp(
      r'^[A-Za-z]{6,9}, (\d{2})-([A-Za-z]{3})-(\d{2}) (\d{2}):(\d{2}):(\d{2}) GMT$',
    ).firstMatch(value);
    final asctime = RegExp(
      r'^[A-Za-z]{3} ([A-Za-z]{3}) ([ \d]\d) (\d{2}):(\d{2}):(\d{2}) (\d{4})$',
    ).firstMatch(value);
    if (imf != null) {
      (day, month, year) = (imf[1], imf[2], int.parse(imf[3]!));
      time = [imf[4]!, imf[5]!, imf[6]!];
    } else if (rfc850 != null) {
      (day, month) = (rfc850[1], rfc850[2]);
      // A year that would be more than 50 years ahead means the most recent past one.
      final candidate = now.year ~/ 100 * 100 + int.parse(rfc850[3]!);
      year = candidate > now.year + 50 ? candidate - 100 : candidate;
      time = [rfc850[4]!, rfc850[5]!, rfc850[6]!];
    } else if (asctime != null) {
      (month, day, year) = (
        asctime[1],
        asctime[2]!.trim(),
        int.parse(asctime[6]!),
      );
      time = [asctime[3]!, asctime[4]!, asctime[5]!];
    }
    final monthIndex = month == null
        ? -1
        : _months.indexOf(month.toLowerCase());
    if (year == null || monthIndex < 0 || day == null || time == null) {
      return null;
    }
    final d = int.parse(day);
    final (h, m, sec) = (
      int.parse(time[0]),
      int.parse(time[1]),
      int.parse(time[2]),
    );
    final daysInMonth = DateTime.utc(year, monthIndex + 2, 0).day;
    // Second 60 is the leap second HTTP-date allows; every other overflow is an invalid date.
    if (d < 1 || d > daysInMonth || h > 23 || m > 59 || sec > 60) {
      return null;
    }
    return DateTime.utc(year, monthIndex + 1, d, h, m, sec);
  }

  /// Switches [proposal]'s server to its `public_url`.
  ///
  /// Everything fetched from the entered origin is discarded: discovery and
  /// the OpenID configuration are fetched again from `public_url`.
  Future<AddServerResult> confirmSwitch(ServerSwitchRequired proposal) =>
      _guarded(() async {
        final origin = proposal.publicUrl;
        final problem = _originProblem(origin);
        if (problem != null) {
          return AddServerRejected(problem, _httpsRequired);
        }
        final info = await _discovery(origin);
        final publicUrl = info.publicUrl;
        if (publicUrl != null &&
            (!_isHttpUrl(publicUrl) || _normalized(publicUrl) != origin)) {
          throw const _AddServerFailure(
            AddServerProblem.signInConfigurationInvalid,
            _invalidSignIn,
          );
        }
        await load();
        return _accept(origin, info);
      });

  /// Stores the server at [origin], or leaves the list exactly as it was.
  ///
  /// A failed write puts back the list as it was when this call began. That assumes one add or
  /// switch at a time on this registry: a second one that saved in between would be undone by
  /// the rollback. The app keeps to one at a time: its address screen sends one request until
  /// it ends, and nothing else saves a server meanwhile.
  Future<AddServerResult> _accept(Uri origin, ServerInfo info) async {
    final link = info.links['openid-configuration'];
    if (link == null || !_isHttpUrl(link) || link.origin != origin.origin) {
      throw const _AddServerFailure(
        AddServerProblem.signInConfigurationInvalid,
        _invalidSignIn,
      );
    }
    final (json, response) = await _fetchJson(
      link,
      malformed: AddServerProblem.signInConfigurationInvalid,
    );
    final metadata = OpenIdMetadata.validated(json, expectedIssuer: origin);
    final server = Server(
      origin: origin,
      info: info,
      metadata: metadata,
      metadataExpiresAt: _clock().add(
        _cacheLifetime(response.headers['cache-control']),
      ),
    );
    final before = List<Server>.of(_servers);
    _servers
      ..removeWhere((stored) => stored.origin == origin)
      ..add(server);
    try {
      await _storage.save(_servers);
    } on Object {
      // What is in memory must be what is on disk, so a failed write leaves no trace.
      _servers
        ..clear()
        ..addAll(before);
      throw _AddServerFailure(
        AddServerProblem.storageFailed,
        _notSaved,
        origin: origin,
      );
    }
    return ServerAdded(server);
  }

  Future<AddServerResult> _guarded(
    Future<AddServerResult> Function() body,
  ) async {
    try {
      return await body();
    } on _AddServerFailure catch (failure) {
      return AddServerRejected(
        failure.problem,
        failure.message,
        origin: failure.origin,
      );
    } on InvalidSignInConfiguration {
      return const AddServerRejected(
        AddServerProblem.signInConfigurationInvalid,
        _invalidSignIn,
      );
    } on http.ClientException {
      return const AddServerRejected(
        AddServerProblem.unreachable,
        _unreachable,
      );
    } on TimeoutException {
      return const AddServerRejected(
        AddServerProblem.unreachable,
        _unreachable,
      );
    }
  }

  Future<ServerInfo> _discovery(Uri origin) async {
    final (json, _) = await _fetchJson(
      origin.resolve(_discoveryPath),
      malformed: AddServerProblem.notAStubeServer,
    );
    try {
      return ServerInfo.fromJson(json);
    } on FormatException {
      throw const _AddServerFailure(
        AddServerProblem.notAStubeServer,
        _notAStubeServer,
      );
    } on TypeError {
      throw const _AddServerFailure(
        AddServerProblem.notAStubeServer,
        _notAStubeServer,
      );
    }
  }

  /// Fetches and decodes a JSON document, bounded in time and size.
  ///
  /// [malformed] is the problem reported when the document is missing, too
  /// large or not JSON: the caller knows whether it asked for a discovery
  /// document or for sign-in configuration.
  Future<(Map<String, dynamic>, http.Response)> _fetchJson(
    Uri url, {
    required AddServerProblem malformed,
  }) async {
    final http.Response response;
    try {
      response = await _http
          .get(url, headers: const {'accept': 'application/json'})
          .timeout(_timeout);
    } on http.ClientException {
      throw const _AddServerFailure(AddServerProblem.unreachable, _unreachable);
    } on TimeoutException {
      throw const _AddServerFailure(AddServerProblem.unreachable, _unreachable);
    }
    if (response.statusCode == 404 || response.statusCode == 410) {
      throw _AddServerFailure(malformed, _messageFor(malformed));
    }
    if (response.statusCode < 200 || response.statusCode >= 300) {
      throw const _AddServerFailure(AddServerProblem.unreachable, _unreachable);
    }
    if (response.bodyBytes.length > _maxDocumentBytes) {
      throw _AddServerFailure(malformed, _messageFor(malformed));
    }
    try {
      final decoded = jsonDecode(utf8.decode(response.bodyBytes));
      if (decoded is Map<String, dynamic>) {
        return (decoded, response);
      }
      if (decoded is Map) {
        return (
          {
            for (final entry in decoded.entries)
              entry.key.toString(): entry.value,
          },
          response,
        );
      }
    } on FormatException {
      // Fall through to the failure below.
    }
    throw _AddServerFailure(malformed, _messageFor(malformed));
  }

  static String _messageFor(AddServerProblem problem) =>
      problem == AddServerProblem.notAStubeServer
      ? _notAStubeServer
      : _invalidSignIn;

  /// The stored server, or its discovery document alone when the metadata no
  /// longer belongs to it.
  static Server _restored(Server server) {
    final metadata = server.metadata;
    if (metadata == null) {
      return server;
    }
    try {
      metadata.checkBelongs(server.origin);
      return server;
    } on InvalidSignInConfiguration {
      return Server(origin: server.origin, info: server.info);
    }
  }

  /// The origin of [input], with `https` when the person typed no scheme.
  Uri? _origin(String input) {
    final trimmed = input.trim();
    if (trimmed.isEmpty) {
      return null;
    }
    final uri = Uri.tryParse(
      trimmed.contains('://') ? trimmed : 'https://$trimmed',
    );
    if (uri == null || !_isHttpUrl(uri)) {
      return null;
    }
    return _normalized(uri);
  }

  /// [url] without path, query, fragment or userinfo.
  static Uri _normalized(Uri url) => Uri(
    scheme: url.scheme.toLowerCase(),
    host: url.host.toLowerCase(),
    port: url.hasPort ? url.port : null,
  );

  /// Whether [url] is a plain `http(s)` URL with a host and no userinfo.
  static bool _isHttpUrl(Uri url) =>
      url.host.isNotEmpty &&
      url.userInfo.isEmpty &&
      (url.scheme == 'https' || url.scheme == 'http');

  /// Whether the app may talk to [origin] at all: `https`, or in a debug registry plain `http` on
  /// loopback and `10.0.2.2` only. A caller asks before it shows a prompt about an address.
  bool allowsOrigin(Uri origin) => _originProblem(origin) == null;

  AddServerProblem? _originProblem(Uri origin) {
    if (origin.scheme == 'https') {
      return null;
    }
    if (_allowInsecureOrigins && _insecureHosts.contains(origin.host)) {
      return null;
    }
    return AddServerProblem.httpsRequired;
  }

  /// The lifetime a `Cache-Control` header grants; zero means "do not reuse".
  static Duration _cacheLifetime(String? header) {
    if (header == null) {
      return Duration.zero;
    }
    var lifetime = Duration.zero;
    for (final directive in header.split(',')) {
      final parts = directive.trim().toLowerCase().split('=');
      switch (parts.first) {
        case 'no-store' || 'no-cache':
          return Duration.zero;
        case 'max-age' when parts.length == 2:
          final seconds = int.tryParse(parts[1].replaceAll('"', ''));
          if (seconds != null && seconds > 0) {
            lifetime = Duration(seconds: seconds);
          }
      }
    }
    return lifetime;
  }
}

final class _AddServerFailure implements Exception {
  const _AddServerFailure(this.problem, this.message, {this.origin});

  final AddServerProblem problem;
  final String message;
  final Uri? origin;
}

/// One collection being copied by [ServerRegistry._frozen]: the source's iterator and the copy
/// built so far.
final class _Copy {
  _Copy(Object source)
    : _entries = source is Map
          ? source.entries.map((e) => (e.key.toString(), e.value)).iterator
          : (source as List).map((v) => (null as String?, v)).iterator,
      _isMap = source is Map;

  final Iterator<(String?, Object?)> _entries;
  final bool _isMap;
  final _map = <String, Object?>{};
  final _list = <Object?>[];
  String? _key;

  Object? current;

  bool advance() {
    if (!_entries.moveNext()) {
      return false;
    }
    final entry = _entries.current;
    _key = entry.$1;
    current = entry.$2;
    return true;
  }

  void put(Object? value) {
    if (_isMap) {
      _map[_key!] = value;
    } else {
      _list.add(value);
    }
  }

  Object frozen() => _isMap
      ? Map<String, Object?>.unmodifiable(_map)
      : List<Object?>.unmodifiable(_list);
}
