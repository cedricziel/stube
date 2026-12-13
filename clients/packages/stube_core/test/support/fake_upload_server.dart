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
/// [events] gets `METHOD path` for every request, to be ordered against the test's own.
class FakeUploadServer {
  FakeUploadServer({this.events});

  final List<String>? events;
  final seen = <Seen>[];

  /// Appended to the `Upload-Limit` of a creation, such as `, max-append-size=3`.
  String limitExtra = '';

  /// Answers a request itself when it returns a response; null lets the server act.
  FutureOr<http.StreamedResponse?> Function(Seen request)? intercept;
  final present = <String>{};
  final _uploads = <String, _Upload>{};
  final _byKey = <String, String>{};

  late final http.Client client = MockClient.streaming(_handle);

  List<Seen> requests(String method) =>
      seen.where((r) => r.method == method).toList();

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

  http.StreamedResponse _conflict() => _respond(
    409,
    type: 'application/problem+json',
    json: {'type': 'urn:stube:problem:conflict', 'title': 't', 'status': 409},
  );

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
      final length = int.parse(s.headers['upload-length']!);
      final id = _byKey[s.headers['idempotency-key']!] ??= uploadId(
        _uploads.length + 1,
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
          'upload-offset': '${u.data.length}',
          'upload-limit': 'max-size=$length, max-age=3600$limitExtra',
        },
      );
    }
    final u = _uploads[s.path.split('/').last];
    if (u == null) return _respond(404);
    if (s.method == 'HEAD') return _held(u, 204);
    final offset = int.parse(s.headers['upload-offset']!);
    if (u.complete) {
      return offset == u.length && s.body.isEmpty
          ? _completion(u)
          : _conflict();
    }
    if (offset != u.data.length) return _conflict();
    u.data.addAll(s.body);
    u.complete = s.headers['upload-complete'] == '?1';
    return u.complete ? _completion(u) : _held(u, 204);
  }
}
