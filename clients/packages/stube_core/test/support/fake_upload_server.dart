import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/upload.dart';

/// One request as the fake server saw it.
typedef Seen = ({
  String method,
  String path,
  Map<String, String> headers,
  List<int> body,
});

/// The bytes of one upload; [opens] holds the `(offset, length)` of every `open`.
class BytesSource implements UploadSource {
  BytesSource(this.bytes);

  final List<int> bytes;
  final opens = <(int, int)>[];

  @override
  Stream<List<int>> open(int offset, int length) {
    opens.add((offset, length));
    return Stream.value(bytes.sublist(offset, offset + length));
  }
}

/// The id (a UUID, as the server makes them) of the [n]th upload.
String uploadId(int n) => '00000000-0000-4000-8000-${'$n'.padLeft(12, '0')}';

class _Upload {
  _Upload(this.id, this.length, this.blake3);

  final String id;
  final int length;
  final String blake3;
  final data = <int>[];
  bool complete = false;
}

/// A server that speaks just enough of the upload protocol, over `MockClient`.
///
/// It follows `stube-blobs` (`upload.rs` create and `existing`, `append.rs`):
/// - a fresh creation answers 201 with `Upload-Complete: ?0`, `Upload-Offset` and an
///   `Upload-Limit`; the replay of an unfinished one answers the same with the current offset;
/// - the replay of a finished creation answers 201 with `Upload-Complete: ?1`, `Location`
///   and the stored completion, and no `Upload-Limit`;
/// - a creation that failed replays its stored problem (see [failCreation]);
/// - a finished upload replays its completion for any `PATCH` with `Upload-Complete: ?1`
///   at its own offset, whatever the body, and answers any other `PATCH` with the 409
///   `upload-completed` problem;
/// - an append at another offset is a 409 `mismatching-upload-offset` problem; an unknown
///   or expired upload is a 404 or 410 (see [forget]);
/// - `HEAD` answers `Upload-Offset`, `Upload-Complete`, `Upload-Length`, `Cache-Control:
///   no-store` and an `Upload-Limit` of `max-size` and `max-age` (plus [limitExtra]).
///
/// [events] gets `METHOD path` for every request, to be ordered against the test's own.
class FakeUploadServer {
  FakeUploadServer({this.events});

  final List<String>? events;
  final seen = <Seen>[];

  /// Makes the server process a request and then drop the connection, as when a response
  /// is lost on the way back.
  bool Function(Seen request)? loseResponse;

  /// Appended to the `Upload-Limit` of a creation, such as `, max-append-size=3`.
  String limitExtra = '';

  /// Answers a request itself when it returns a response; null lets the server act.
  FutureOr<http.StreamedResponse?> Function(Seen request)? intercept;
  final present = <String>{};
  final _uploads = <String, _Upload>{};
  final _byKey = <String, String>{};
  final _gone = <String, int>{};
  final _failed = <String, http.StreamedResponse>{};

  late final http.Client client = MockClient.streaming(_handle);

  List<Seen> requests(String method) =>
      seen.where((r) => r.method == method).toList();

  /// How many uploads the server holds.
  int get uploadCount => _uploads.length;

  List<int> stored(String id) => _uploads[id]!.data;

  /// An upload that exists already, as if an earlier call had created it.
  void seed(
    String id, {
    required String key,
    required String blake3,
    required int length,
    List<int> stored = const [],
    bool complete = false,
  }) {
    _uploads[id] = _Upload(id, length, blake3)
      ..data.addAll(stored)
      ..complete = complete;
    _byKey[key] = id;
  }

  http.StreamedResponse _respond(
    int status, {
    Map<String, String> headers = const {},
    Map<String, Object?>? json,
    String type = 'application/json',
  }) => http.StreamedResponse(
    Stream.value(json == null ? const [] : utf8.encode(jsonEncode(json))),
    status,
    headers: {if (json != null) 'content-type': type, ...headers},
  );

  http.StreamedResponse _problem(int status, String type) => _respond(
    status,
    type: 'application/problem+json',
    json: {'type': type, 'title': 't', 'status': status},
  );

  http.StreamedResponse _conflict() => _problem(
    409,
    'https://iana.org/assignments/http-problem-types#mismatching-upload-offset',
  );

  /// Makes a creation with [key] replay a stored failure, as a failed upload does.
  void failCreation(String key, int status, String type) =>
      _failed[key] = _problem(status, type);

  /// Forgets an upload, as when it expired: later requests for it answer [status].
  void forget(String id, {int status = 404}) {
    _uploads.remove(id);
    _gone[id] = status;
  }

  http.StreamedResponse _held(_Upload u, int status) => _respond(
    status,
    headers: {
      'upload-offset': '${u.data.length}',
      'upload-complete': u.complete ? '?1' : '?0',
      'upload-length': '${u.length}',
      'upload-limit': 'max-size=${u.length}, max-age=3600$limitExtra',
      if (status == 204 || status == 200) 'cache-control': 'no-store',
    },
  );

  http.StreamedResponse _completion(_Upload u) => _respond(
    201,
    headers: {
      'location': '/api/v1/uploads/${u.id}',
      'upload-offset': '${u.data.length}',
      'upload-complete': '?1',
    },
    json: {
      'upload_id': u.id,
      'blake3': u.blake3,
      'sha256': 'aa' * 32,
      'size': u.data.length,
      'media_type': null,
      'claim_expires_at': '2031-01-01T00:00:00Z',
    },
  );

  Future<http.StreamedResponse> _handle(
    http.BaseRequest request,
    http.ByteStream body,
  ) async {
    final s = (
      method: request.method,
      path: request.url.path,
      headers: {...request.headers},
      body: await body.toBytes(),
    );
    seen.add(s);
    events?.add('${s.method} ${s.path}');
    final custom = await intercept?.call(s);
    if (custom != null) return custom;
    final response = _route(s);
    if (loseResponse?.call(s) ?? false) throw http.ClientException('lost');
    return response;
  }

  http.StreamedResponse _route(Seen s) {
    if (s.path == '/api/v1/blobs/check') {
      final sent = jsonDecode(utf8.decode(s.body)) as Map<String, dynamic>;
      final hashes = (sent['hashes'] as List<dynamic>).cast<String>();
      return _respond(
        200,
        json: {
          'present': [
            for (final h in hashes.where(present.contains))
              {'blake3': h, 'expires_at': '2030-01-02T03:04:05Z'},
          ],
          'absent': hashes.where((h) => !present.contains(h)).toList(),
        },
      );
    }
    if (s.method == 'POST') {
      final failed = _failed[s.headers['idempotency-key']];
      if (failed != null) return failed;
      final length = int.parse(s.headers['upload-length']!);
      final id = _byKey[s.headers['idempotency-key']!] ??= uploadId(
        _uploads.length + _gone.length + 1,
      );
      final u = _uploads.putIfAbsent(
        id,
        () => _Upload(id, length, s.headers['stube-blake3']!),
      );
      if (u.complete) return _completion(u);
      return _respond(
        201,
        headers: {
          'location': '/api/v1/uploads/$id',
          'upload-complete': '?0',
          'upload-offset': '${u.data.length}',
          'upload-limit': 'max-size=$length, max-age=3600$limitExtra',
        },
      );
    }
    final id = s.path.split('/').last;
    final u = _uploads[id];
    if (u == null) return _respond(_gone[id] ?? 404);
    if (s.method == 'HEAD') return _held(u, 204);
    final offset = int.parse(s.headers['upload-offset']!);
    if (u.complete) {
      return s.headers['upload-complete'] == '?1' && offset == u.data.length
          ? _completion(u)
          : _problem(409, 'urn:stube:problem:blobs:upload-completed');
    }
    if (offset != u.data.length) return _conflict();
    u.data.addAll(s.body);
    u.complete = s.headers['upload-complete'] == '?1';
    return u.complete ? _completion(u) : _held(u, 204);
  }
}
