import 'dart:convert';

/// One claim of a JWT's payload, decoded but not verified.
///
/// The client only reads claims the server already verified for the request it
/// answers (such as the access token's household); a value the server must
/// trust is never taken from here.
String? unverifiedClaim(String token, String name) {
  final parts = token.split('.');
  if (parts.length != 3) {
    return null;
  }
  try {
    final payload = jsonDecode(
      utf8.decode(base64Url.decode(base64Url.normalize(parts[1]))),
    );
    if (payload is Map<String, dynamic>) {
      final value = payload[name];
      if (value is String) {
        return value;
      }
    }
  } on FormatException {
    return null;
  }
  return null;
}
