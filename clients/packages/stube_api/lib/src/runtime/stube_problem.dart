import 'dart:convert';

import 'package:http/http.dart' as http;

/// A typed RFC 9457 problem returned by the server.
class StubeProblem implements Exception {
  /// A problem with [status], [type] and [title]; [extensions] keeps any extra
  /// members of the problem document.
  const StubeProblem({
    required this.type,
    required this.title,
    required this.status,
    this.detail,
    this.extensions = const {},
    this.retryAfter,
  });

  /// Parses [response], falling back to `about:blank` when it is not a problem
  /// document.
  factory StubeProblem.fromResponse(http.Response response) {
    final retryAfter = _retryAfter(response.headers['retry-after']);
    final contentType = (response.headers['content-type'] ?? '')
        .split(';')
        .first
        .trim()
        .toLowerCase();
    if (contentType == 'application/problem+json') {
      try {
        final decoded = jsonDecode(utf8.decode(response.bodyBytes));
        if (decoded is Map) {
          final problem = decoded.map(
            (key, value) => MapEntry(key.toString(), value),
          );
          final extensions = Map<String, Object?>.from(problem)
            ..removeWhere(
              (key, _) =>
                  const ['type', 'title', 'status', 'detail'].contains(key),
            );
          return StubeProblem(
            type: problem['type'] is String
                ? problem['type']! as String
                : 'about:blank',
            title: problem['title'] is String
                ? problem['title']! as String
                : response.reasonPhrase ?? 'HTTP ${response.statusCode}',
            status: response.statusCode,
            detail: problem['detail'] is String
                ? problem['detail']! as String
                : null,
            extensions: extensions,
            retryAfter: retryAfter,
          );
        }
      } on FormatException {
        // Not JSON after all: fall through to `about:blank`.
      }
    }
    return StubeProblem(
      type: 'about:blank',
      title: response.reasonPhrase ?? 'HTTP ${response.statusCode}',
      status: response.statusCode,
      retryAfter: retryAfter,
    );
  }

  /// The problem type URI.
  final String type;

  /// A short, human-readable summary.
  final String title;

  /// The HTTP status.
  final int status;

  /// A human-readable explanation, when the server sent one.
  final String? detail;

  /// Problem members beyond `type`, `title`, `status` and `detail`.
  final Map<String, Object?> extensions;

  /// The delay from `Retry-After`, when present and numeric.
  final Duration? retryAfter;

  static Duration? _retryAfter(String? value) {
    final seconds = int.tryParse(value ?? '');
    return seconds == null ? null : Duration(seconds: seconds);
  }

  @override
  String toString() => 'StubeProblem($status $type): $title';
}
