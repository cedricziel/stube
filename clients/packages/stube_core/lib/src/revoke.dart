import 'package:http/http.dart' as http;

import 'canonical_origin.dart';
import 'oauth_client.dart';
import 'server.dart';

/// [server]'s revocation endpoint when it is on the server's own origin, the only place a
/// refresh token may be sent.
Uri? trustedRevocationEndpoint(Server server) {
  final endpoint = server.metadata?.revocationEndpoint;
  return endpoint != null &&
          canonicalOrigin(endpoint) == canonicalOrigin(server.origin)
      ? endpoint
      : null;
}

/// Ends the grant of [refreshToken] at [endpoint]; false when the server did not confirm it.
Future<bool> revokeRefreshToken(
  http.Client client,
  Uri endpoint,
  String refreshToken, {
  String clientId = appClientId,
  Duration timeout = const Duration(seconds: 10),
}) async {
  try {
    final response = await client
        .post(
          endpoint,
          headers: const {
            'accept': 'application/json',
            'content-type': 'application/x-www-form-urlencoded',
          },
          body: {
            'token': refreshToken,
            'token_type_hint': 'refresh_token',
            'client_id': clientId,
          },
        )
        .timeout(timeout);
    return response.statusCode == 200;
  } on Exception {
    return false;
  }
}
