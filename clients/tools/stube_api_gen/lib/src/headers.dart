import 'document.dart';

/// Whether the generated method of [operation] takes an `ifMatch` argument.
///
/// The client sends `If-Match` only on a method that is not a read and only when a response
/// of the operation carries an `ETag`, the validator the caller holds. The emitter and the
/// guard share this rule, so a declared `If-Match` header is supported exactly when it
/// becomes an argument.
bool emitsIfMatch(String method, Map<String, Object?> operation) =>
    method != 'get' && hasEtagHeader(operation);

/// Whether a response of [operation] declares an `ETag` header.
bool hasEtagHeader(Map<String, Object?> operation) {
  final responses = objectAt(operation, 'responses');
  for (final response in responses.values) {
    if (response is! Map) continue;
    final map = response.map((key, value) => MapEntry(key.toString(), value));
    if (objectAt(
      map,
      'headers',
    ).keys.any((key) => key.toLowerCase() == 'etag')) {
      return true;
    }
  }
  return false;
}

/// Methods on which the runtime client sends an `Idempotency-Key`.
const _unsafeMethods = {'post', 'put', 'patch', 'delete'};

/// Whether the client supplies the header parameter [name] on [method] of [operation].
bool supportsHeader(
  String method,
  Map<String, Object?> operation,
  String name,
) => switch (name.toLowerCase()) {
  'idempotency-key' => _unsafeMethods.contains(method),
  'if-match' => emitsIfMatch(method, operation),
  _ => false,
};
