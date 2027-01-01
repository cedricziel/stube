import 'dart:convert';

import 'package:http/http.dart' as http;

import 'household_server.dart';

/// The Hub server, until told to refuse some paths even with a fresh token.
class RefusingClient extends http.BaseClient {
  RefusingClient(this.server);

  final http.BaseClient server;
  bool Function(String path) refuses = (_) => false;

  /// The server ended the sign-in: a refresh answers `invalid_grant`.
  var ended = false;

  /// Paths the server no longer lets this person read.
  bool Function(String path) forbids = (_) => false;

  /// [refuses], for reads only.
  bool Function(String path) refusesReads = (_) => false;

  /// Runs before each refusal.
  void Function()? onRefused;

  /// Paths whose object is gone.
  bool Function(String path) misses = (_) => false;

  /// The household a renewed token is bound to.
  var household = homeId;

  final asked = <String>[];

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final path = request.url.path;
    asked.add(path);
    if (path == '/oauth/token' &&
        request is http.Request &&
        request.bodyFields['grant_type'] == 'refresh_token') {
      return ended
          ? _json(400, {'error': 'invalid_grant'})
          : _json(200, {
              'access_token': accessFor(household),
              'refresh_token': 'refresh-SECRET-2',
              'expires_in': 3600,
            });
    }
    if (forbids(path)) {
      return _json(403, {
        'type': 'urn:stube:problem:forbidden',
        'title': 'Forbidden',
        'status': 403,
      }, 'application/problem+json');
    }
    if (misses(path)) {
      return _json(404, {
        'type': 'urn:stube:problem:not-found',
        'title': 'Not found',
        'status': 404,
      }, 'application/problem+json');
    }
    if (refuses(path) || (request.method == 'GET' && refusesReads(path))) {
      onRefused?.call();
      return _json(401, {
        'type': 'urn:stube:problem:unauthenticated',
        'title': 'Unauthenticated',
        'status': 401,
      }, 'application/problem+json');
    }
    return server.send(request);
  }

  static http.StreamedResponse _json(
    int status,
    Object body, [
    String type = 'application/json',
  ]) => http.StreamedResponse(
    Stream.value(utf8.encode(jsonEncode(body))),
    status,
    headers: {'content-type': type},
  );
}
