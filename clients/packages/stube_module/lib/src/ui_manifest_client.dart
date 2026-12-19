import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

/// Reads the UI manifest body (`GET /api/v1/ui/manifest`).
typedef UiManifestReader = Future<Map<String, Object?>> Function();

/// Why the manifest could not be read.
enum UiManifestFailure {
  /// The server no longer accepts the app's token (401 after one refresh).
  signInAgain,

  /// The session may not read the manifest (403 `urn:stube:problem:forbidden`):
  /// web modules show the problem and native modules keep working.
  forbidden,

  /// The server, the network or the reply was unusable.
  unavailable,

  /// The session changed while the request ran; the reply belongs to nobody.
  superseded,
}

/// A failed [UiManifestClient.read].
final class UiManifestException implements Exception {
  /// Creates the failure.
  const UiManifestException(this.failure);

  /// What went wrong.
  final UiManifestFailure failure;

  @override
  String toString() => 'UiManifestException(${failure.name})';
}

/// Reads the manifest with the app's bearer token, which never leaves this
/// request: the host page gets only the parts of the body it renders.
final class UiManifestClient {
  /// Creates a client for the server at [origin]. [token] returns the access
  /// token, a fresh one when [refresh] is true, or null when none is usable.
  const UiManifestClient({
    required this.origin,
    required this.token,
    required this.httpClient,
    required this.isCurrent,
    required this.household,
    this.timeout = const Duration(seconds: 10),
  });

  /// Reads the manifest for [session]'s account.
  factory UiManifestClient.forSession(
    AccountSession session, {
    required http.Client httpClient,
    required bool Function() isCurrent,
  }) => UiManifestClient(
    origin: session.server.origin,
    token: ({required refresh}) =>
        refresh ? session.tokens.refresh() : session.tokens.accessTokenFor(),
    httpClient: httpClient,
    isCurrent: isCurrent,
    household: () => session.tokens.household,
  );

  /// The server's origin.
  final Uri origin;

  /// The access token source.
  final Future<String?> Function({required bool refresh}) token;

  /// Shared HTTP transport; it must not carry cookies.
  final http.Client httpClient;

  /// Whether the session that asked is still the active one.
  final bool Function() isCurrent;

  /// The current token household, which can change without replacing the session.
  final String? Function() household;

  /// How long one request may take.
  final Duration timeout;

  /// The manifest body; throws [UiManifestException].
  Future<Map<String, Object?>> read() async {
    final requestedHousehold = household();
    void checkScope() {
      if (!isCurrent() || household() != requestedHousehold) {
        throw const UiManifestException(UiManifestFailure.superseded);
      }
    }

    checkScope();
    var response = await _request(refresh: false, checkScope: checkScope);
    checkScope();
    if (response.statusCode == 401) {
      response = await _request(refresh: true, checkScope: checkScope);
      checkScope();
    }
    switch (response.statusCode) {
      case 200:
        try {
          final body = jsonDecode(utf8.decode(response.bodyBytes));
          if (body is Map<String, Object?>) return body;
        } on FormatException {
          // Falls through to unavailable.
        }
        throw const UiManifestException(UiManifestFailure.unavailable);
      case 401:
        throw const UiManifestException(UiManifestFailure.signInAgain);
      case 403:
        throw const UiManifestException(UiManifestFailure.forbidden);
      default:
        throw const UiManifestException(UiManifestFailure.unavailable);
    }
  }

  Future<http.Response> _request({
    required bool refresh,
    required void Function() checkScope,
  }) async {
    String? value;
    try {
      value = await token(refresh: refresh);
    } on Object {
      value = null;
    }
    checkScope();
    if (value == null) {
      throw UiManifestException(
        refresh ? UiManifestFailure.signInAgain : UiManifestFailure.unavailable,
      );
    }

    try {
      return await httpClient
          .get(
            origin.resolve('/api/v1/ui/manifest'),
            headers: {
              'authorization': 'Bearer $value',
              'accept': 'application/json',
            },
          )
          .timeout(timeout);
    } on Exception {
      throw const UiManifestException(UiManifestFailure.unavailable);
    }
  }
}
