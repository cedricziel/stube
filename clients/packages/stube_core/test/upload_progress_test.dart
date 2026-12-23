import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/fake_upload_server.dart';

final _hash = 'ab' * 32;
final _bytes = Uint8List.fromList(List.generate(10, (i) => i + 1));

void main() {
  late FakeUploadServer server;
  late InMemoryUploadStateStore store;
  var keys = 0;

  Future<UploadResult> run({void Function(int bytes)? onProgress}) =>
      ResumableUploader(
        client: StubeClient(
          baseUrl: Uri.parse('https://home.example.org'),
          bearerToken: () => 'tok',
          httpClient: server.client,
        ),
        store: store,
        chunkBytes: 4,
        newIdempotencyKey: () => 'key-${++keys}',
      ).upload(
        itemKey: 'item',
        blake3: _hash,
        size: 10,
        source: BytesSource(_bytes),
        onProgress: onProgress,
      );

  setUp(() {
    keys = 0;
    server = FakeUploadServer();
    store = InMemoryUploadStateStore();
  });

  test('every_offset_the_server_confirmed_is_reported_in_order', () async {
    final seen = <int>[];

    final result = await run(onProgress: seen.add);

    expect(result, isA<UploadCompleted>());
    expect(seen, [4, 8, 10]);
  });

  test('a_resumed_upload_reports_from_the_offset_the_server_holds', () async {
    var patches = 0;
    server.intercept = (r) => r.method == 'PATCH' && ++patches >= 2
        ? throw http.ClientException('LEAK')
        : null;
    final first = <int>[];
    expect(await run(onProgress: first.add), isA<UploadFailed>());
    expect(first, [4]);
    server.intercept = null;
    final second = <int>[];

    final result = await run(onProgress: second.add);

    expect(result, isA<UploadCompleted>());
    expect(second, [4, 8, 10]);
  });

  test('a_callback_that_throws_does_not_fail_the_upload', () async {
    var calls = 0;

    final result = await run(
      onProgress: (_) {
        calls++;
        throw StateError('the screen is gone');
      },
    );

    expect(result, isA<UploadCompleted>());
    expect(calls, 3);
    expect(server.stored(uploadId(1)), _bytes);
  });
}
