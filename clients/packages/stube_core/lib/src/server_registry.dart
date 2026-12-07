import 'dart:convert';

import 'package:http/http.dart' as http;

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

  /// The origin could not be reached.
  unreachable,
}

/// The server was refused and nothing was stored.
final class AddServerRejected extends AddServerResult {
  /// Creates a refusal with the [problem] and its user-facing [message].
  const AddServerRejected(this.problem, this.message);

  /// The reason the server was refused.
  final AddServerProblem problem;

  /// A message the app can show to the person.
  final String message;
}

const _httpsRequired = 'This server needs HTTPS';
const _notAStubeServer = 'No Stube server found at this address';
const _invalidSignIn = "This server's sign-in configuration is invalid";
const _unreachable = 'Could not reach this server';
const _discoveryPath = '/.well-known/stube';

/// The servers the person added, by origin.
///
/// Adding a server fetches its discovery document and the OpenID configuration
/// it links. Release builds accept only `https` origins; [ServerRegistry.debug]
/// also accepts `http` on loopback and the Android emulator host for the
/// throwaway test server. A discovery document whose `public_url` differs from
/// the entered origin yields [ServerSwitchRequired]; only
/// [confirmSwitch] stores the server, from `public_url`.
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
  Future<void> load() => _loaded ??= _load();

  Future<void> _load() async {
    final stored = await _storage.load();
    _servers
      ..clear()
      ..addAll(stored);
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
    if (publicUrl != null && !_isHttpUrl(publicUrl)) {
      throw const _AddServerFailure(
        AddServerProblem.signInConfigurationInvalid,
        _invalidSignIn,
      );
    }
    if (publicUrl != null && publicUrl.origin != origin.origin) {
      return ServerSwitchRequired(
        publicUrl: publicUrl,
        name: info.name,
        enteredOrigin: origin,
      );
    }
    return _accept(origin, info);
  });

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
            (!_isHttpUrl(publicUrl) || publicUrl.origin != origin.origin)) {
          throw const _AddServerFailure(
            AddServerProblem.signInConfigurationInvalid,
            _invalidSignIn,
          );
        }
        await load();
        return _accept(origin, info);
      });

  Future<AddServerResult> _accept(Uri origin, ServerInfo info) async {
    final link = info.links['openid-configuration'];
    if (link == null || !_isHttpUrl(link) || link.origin != origin.origin) {
      throw const _AddServerFailure(
        AddServerProblem.signInConfigurationInvalid,
        _invalidSignIn,
      );
    }
    final response = await _get(link);
    final metadata = OpenIdMetadata.validated(
      _object(response, AddServerProblem.signInConfigurationInvalid),
      expectedIssuer: origin,
    );
    final server = Server(
      origin: origin,
      info: info,
      metadata: metadata,
      metadataExpiresAt: _clock().add(
        _cacheLifetime(response.headers['cache-control']),
      ),
    );
    _servers
      ..removeWhere((stored) => stored.origin == origin)
      ..add(server);
    await _storage.save(_servers);
    return ServerAdded(server);
  }

  Future<AddServerResult> _guarded(
    Future<AddServerResult> Function() body,
  ) async {
    try {
      return await body();
    } on _AddServerFailure catch (failure) {
      return AddServerRejected(failure.problem, failure.message);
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
    }
  }

  Future<ServerInfo> _discovery(Uri origin) async {
    final response = await _get(origin.resolve(_discoveryPath));
    final json = _object(response, AddServerProblem.notAStubeServer);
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

  Future<http.Response> _get(Uri url) async {
    final http.Response response;
    try {
      response = await _http.get(
        url,
        headers: const {'accept': 'application/json'},
      );
    } on http.ClientException {
      throw const _AddServerFailure(AddServerProblem.unreachable, _unreachable);
    }
    if (response.statusCode == 404 || response.statusCode == 410) {
      throw const _AddServerFailure(
        AddServerProblem.notAStubeServer,
        _notAStubeServer,
      );
    }
    if (response.statusCode < 200 || response.statusCode >= 300) {
      throw const _AddServerFailure(AddServerProblem.unreachable, _unreachable);
    }
    return response;
  }

  Map<String, dynamic> _object(
    http.Response response,
    AddServerProblem problem,
  ) {
    try {
      final decoded = jsonDecode(utf8.decode(response.bodyBytes));
      if (decoded is Map<String, dynamic>) {
        return decoded;
      }
      if (decoded is Map) {
        return {
          for (final entry in decoded.entries)
            entry.key.toString(): entry.value,
        };
      }
    } on FormatException {
      // Fall through to the failure below.
    }
    throw _AddServerFailure(
      problem,
      problem == AddServerProblem.notAStubeServer
          ? _notAStubeServer
          : _invalidSignIn,
    );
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
    if (uri == null ||
        uri.host.isEmpty ||
        (uri.scheme != 'https' && uri.scheme != 'http')) {
      return null;
    }
    return Uri(
      scheme: uri.scheme.toLowerCase(),
      host: uri.host.toLowerCase(),
      port: uri.hasPort ? uri.port : null,
    );
  }

  static bool _isHttpUrl(Uri url) =>
      url.host.isNotEmpty && (url.scheme == 'https' || url.scheme == 'http');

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
  const _AddServerFailure(this.problem, this.message);

  final AddServerProblem problem;
  final String message;
}
