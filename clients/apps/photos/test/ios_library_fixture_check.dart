import 'dart:convert';

import 'package:crypto/crypto.dart';

/// Compares an enumerated set with operator-known, SHA-256 hashed local ids.
/// Neither the ids nor their digests need to be written to test output.
bool matchesExactFixtureIds(
  Iterable<String> localIds,
  Iterable<String> expectedSha256,
) {
  final expected = expectedSha256.toList(growable: false);
  final ids = localIds.toList(growable: false);
  if (expected.isEmpty || expected.any((value) => !_isSha256(value))) {
    return false;
  }
  if (expected.toSet().length != expected.length ||
      ids.length != expected.length) {
    return false;
  }
  final observed = ids.map(_fingerprint).toSet();
  return observed.length == ids.length &&
      observed.length == expected.length &&
      observed.containsAll(expected);
}

String _fingerprint(String localId) =>
    sha256.convert(utf8.encode(localId)).toString();

bool _isSha256(String value) =>
    value.length == 64 && RegExp(r'^[0-9a-f]{64}$').hasMatch(value);
