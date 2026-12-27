import 'dart:async';
import 'dart:convert';
import 'dart:math';

import 'package:http/http.dart' as http;

/// Safe outcomes for display. Never propagate server text or transport errors.
enum GuestFailure {
  /// No usable upload grant.
  closed,

  /// No receipt. Retry only with the same selection.
  uncertain,

  /// The server declined the file.
  refused,
}

/// A pasted link, held only until the guest approves the origin.
final class GuestRequest {
  GuestRequest._(this.origin, this._token);

  /// The complete destination to review before redemption.
  final String origin;
  final String _token;

  /// Accept only the form minted by the share service.
  static GuestRequest? parse(String text) {
    final match = RegExp(
      r'^(https://(?:[a-zA-Z0-9.-]+|\[[0-9a-fA-F:]+\])(?::[0-9]{1,5})?)/s/#([a-zA-Z0-9_-]{43})$',
    ).firstMatch(text);
    if (match == null) return null;
    final uri = Uri.tryParse(match[1]!);
    if (uri == null || uri.port < 1 || uri.port > 65535) return null;
    return GuestRequest._(uri.origin, match[2]!);
  }

  /// Redeem through a dedicated anonymous client after origin confirmation.
  Future<GuestGrant> open(http.Client client) async {
    try {
      final response = await _post(
        client,
        Uri.parse('$origin/api/v1/share-links/redeem'),
        (request) {
          request.headers['content-type'] = 'application/json';
          request.body = jsonEncode({'token': _token});
        },
      );
      if (response.statusCode != 200) {
        response.stream.listen(null).cancel().ignore();
        throw GuestFailure.closed;
      }
      final bytes = await _readGrant(response.stream);
      if (jsonDecode(utf8.decode(bytes)) case {
        'access_token': final String bearer,
        'submission_url': final String path,
      }) {
        if (RegExp(
              r'^/api/files/v1/submissions/[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$',
            ).hasMatch(path) &&
            RegExp(r'^[!-~]+$').hasMatch(bearer)) {
          return GuestGrant._(client, Uri.parse('$origin$path'), bearer);
        }
      }
    } catch (_) {
      throw GuestFailure.closed;
    }
    throw GuestFailure.closed;
  }
}

Future<List<int>> _readGrant(Stream<List<int>> body) async {
  final chunks = StreamIterator(body);
  Future<List<int>> read() async {
    final bytes = <int>[];
    while (await chunks.moveNext().timeout(const Duration(seconds: 15))) {
      if (bytes.length + chunks.current.length > 16384) {
        throw GuestFailure.closed;
      }
      bytes.addAll(chunks.current);
    }
    return bytes;
  }

  try {
    return await read().timeout(const Duration(seconds: 30));
  } finally {
    chunks.cancel().ignore();
  }
}

Future<http.StreamedResponse> _post(
  http.Client client,
  Uri url,
  void Function(http.Request) configure,
) {
  final abort = Completer<void>();
  final request = http.AbortableRequest('POST', url, abortTrigger: abort.future)
    ..followRedirects = false;
  configure(request);
  final pending = client.send(request);
  return pending.timeout(
    const Duration(seconds: 30),
    onTimeout: () {
      abort.complete();
      // A transport can still deliver headers after cancellation.
      pending
          .then((response) => response.stream.listen(null).cancel())
          .ignore();
      throw TimeoutException('No response');
    },
  );
}

/// One upload-only authorization, with no access to the member session.
final class GuestGrant {
  GuestGrant._(this._client, this._target, this._bearer);
  final http.Client _client;
  final Uri _target;
  final String _bearer;

  /// Destination object ID supplied by the share service.
  String get folder => _target.pathSegments.last;

  /// Bind retries to one snapshot and one quoted idempotency key.
  Future<void> Function() prepare(String name, List<int> bytes) {
    final random = Random.secure();
    final key = jsonEncode(
      base64Url.encode(List.generate(24, (_) => random.nextInt(256))),
    );
    final snapshot = List<int>.unmodifiable(bytes);
    final url = _target.replace(queryParameters: {'name': name});
    return () async {
      final int status;
      try {
        final response = await _post(_client, url, (request) {
          request.headers.addAll({
            'authorization': 'Bearer $_bearer',
            'content-type': 'application/octet-stream',
            'idempotency-key': key,
          });
          request.bodyBytes = snapshot;
        });
        status = response.statusCode;
        await response.stream.listen(null).cancel();
      } catch (_) {
        throw GuestFailure.uncertain;
      }
      if (status == 204) return;
      if (status >= 300 && status < 400 ||
          const [401, 403, 404].contains(status)) {
        throw GuestFailure.closed;
      }
      if (const [400, 413, 422, 507].contains(status)) {
        throw GuestFailure.refused;
      }
      throw GuestFailure.uncertain;
    };
  }
}
