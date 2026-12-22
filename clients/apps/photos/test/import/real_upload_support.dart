import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart' show addTearDown;
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_upload_state_store.dart';
import 'package:photos/import/import_uploader.dart';
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';

/// One request the server saw.
typedef Seen = ({
  String method,
  String path,
  Map<String, String> headers,
  List<int> body,
});

class _Upload {
  _Upload(this.id, this.length, this.blake3);

  final String id;
  final int length;
  final String blake3;
  final data = <int>[];
  bool complete = false;
}

/// A synthetic server that speaks the upload protocol of `stube-blobs` (blob
/// check, creation under an idempotency key, `PATCH` appends, `HEAD`), so the
/// real SDK uploader can run against it. A response can be held back after the
/// server acted on the request, and a connection can be dropped after it did.
final class MiniUploadServer {
  /// Hashes the server already holds.
  final present = <String>{};

  /// Every request, in order.
  final seen = <Seen>[];

  /// Drops the connection after the server acted, for a request this selects.
  bool Function(Seen request)? loseResponse;

  /// Answers a request this selects with just that status, before the server acts.
  int? Function(Seen request)? failWith;

  /// Holds the answer to the next request this selects until released.
  bool Function(Seen request)? holdWhen;

  /// Completes when a held answer is waiting.
  Completer<void>? held;
  Completer<void>? _release;

  final _uploads = <String, _Upload>{};
  final _byKey = <String, String>{};

  late final http.Client client = MockClient.streaming(_handle);

  /// How many uploads the server made.
  int get uploadCount => _uploads.length;

  /// The idempotency keys the creations carried.
  List<String> get creationKeys => [
    for (final r in seen)
      if (r.method == 'POST' && r.headers.containsKey('idempotency-key'))
        r.headers['idempotency-key']!,
  ];

  /// Holds the next request [when] selects; returns what lets the answer go. Letting it go twice
  /// is harmless.
  void Function() hold(bool Function(Seen request) when) {
    held = Completer<void>();
    _release = Completer<void>();
    holdWhen = when;
    final release = _release!;
    return () {
      if (!release.isCompleted) release.complete();
    };
  }

  /// [hold], and the release is also registered as a teardown of the running test at once, before
  /// anything is awaited: a test that fails while the answer is held never leaves it held for the
  /// teardown that waits on it. The returned release still works for a test that lets it go itself.
  void Function() holdForTheTest(
    bool Function(Seen request) when, {
    void Function(dynamic Function() release) registerTearDown = addTearDown,
  }) {
    final release = hold(when);
    registerTearDown(release);
    return release;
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

  http.StreamedResponse _state(_Upload u, int status) => _respond(
    status,
    headers: {
      'upload-offset': '${u.data.length}',
      'upload-complete': u.complete ? '?1' : '?0',
      'upload-length': '${u.length}',
      'upload-limit': 'max-size=${u.length}, max-age=3600',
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
    final status = failWith?.call(s);
    if (status != null) return _respond(status);
    final response = _route(s);
    if (holdWhen?.call(s) ?? false) {
      holdWhen = null;
      held?.complete();
      await _release!.future;
    }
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
      final length = int.parse(s.headers['upload-length']!);
      final id = _byKey[s.headers['idempotency-key']!] ??=
          '00000000-0000-4000-8000-${'${_uploads.length + 1}'.padLeft(12, '0')}';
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
          'upload-limit': 'max-size=$length, max-age=3600',
        },
      );
    }
    final u = _uploads[s.path.split('/').last];
    if (u == null) return _respond(404);
    if (s.method == 'HEAD') return _state(u, 204);
    final offset = int.parse(s.headers['upload-offset']!);
    if (offset != u.data.length) {
      return _respond(
        409,
        type: 'application/problem+json',
        json: {
          'type': 'https://iana.org/assignments/http-problem-types#mismatching-upload-offset',
          'title': 't',
          'status': 409,
        },
      );
    }
    u.data.addAll(s.body);
    u.complete = s.headers['upload-complete'] == '?1';
    if (u.complete) present.add(u.blake3);
    return u.complete ? _completion(u) : _state(u, 204);
  }
}

/// Staged bytes by staged name; counts how often a source was asked for.
final class BytesSources implements StagedUploadSources {
  /// Sources over [files], keyed by `ImportItemRow.stagedName`.
  BytesSources(this.files);

  final Map<String, List<int>> files;

  /// How many sources were made.
  int made = 0;

  @override
  UploadSource of(ImportItemRow item) {
    made++;
    return _BytesSource(files[item.stagedName]!);
  }
}

final class _BytesSource implements UploadSource {
  _BytesSource(this.bytes);

  final List<int> bytes;

  @override
  Stream<List<int>> open(int offset, int length) =>
      Stream.value(bytes.sublist(offset, offset + length));
}

/// The real SDK uploader over [server], keeping its state in [queue].
ImportUploader realUploader(
  ImportQueue queue,
  MiniUploadServer server,
  BytesSources sources, {
  DateTime Function()? now,
}) => ImportUploader(
  queue: queue,
  uploads: ResumableBlobUploads(
    ResumableUploader(
      client: StubeClient(
        baseUrl: Uri.parse('https://home.example.org'),
        bearerToken: () => 'tok',
        httpClient: server.client,
      ),
      store: ImportUploadStateStore(queue),
      chunkBytes: 4,
    ),
  ),
  sources: sources,
  now: now,
  jitter: () => 1,
);
