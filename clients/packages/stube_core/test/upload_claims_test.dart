import 'dart:io';

import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/fake_upload_server.dart';

final _hash = 'ab' * 32;

/// The claims of 16.2 that no other test states on its own.
void main() {
  ResumableUploader uploader(FakeUploadServer server, {int? chunkBytes}) =>
      ResumableUploader(
        client: StubeClient(
          baseUrl: Uri.parse('https://home.example.org'),
          bearerToken: () => 'tok',
          httpClient: server.client,
        ),
        store: InMemoryUploadStateStore(),
        chunkBytes: chunkBytes ?? defaultUploadChunkBytes,
        newIdempotencyKey: () => 'key',
      );

  test('the_default_chunk_is_eight_mebibytes', () {
    expect(defaultUploadChunkBytes, 8 * 1024 * 1024);
    expect(
      ResumableUploader(
        client: StubeClient(baseUrl: Uri.parse('https://home.example.org')),
        store: InMemoryUploadStateStore(),
      ).chunkBytes,
      defaultUploadChunkBytes,
    );
  });

  test(
    'a_creation_is_sent_with_an_empty_body_and_the_size_in_a_header',
    () async {
      final server = FakeUploadServer();
      final bytes = List.generate(10, (i) => i + 1);

      final result = await uploader(server, chunkBytes: 4).upload(
        itemKey: 'item',
        blake3: _hash,
        size: 10,
        source: BytesSource(bytes),
      );

      expect(result, isA<UploadCompleted>());
      final creation = server.seen.singleWhere(
        (r) => r.method == 'POST' && r.path.endsWith('/uploads'),
      );
      expect(creation.body, isEmpty);
      expect(creation.headers['upload-length'], '10');
      expect(creation.headers.containsKey('repr-digest'), isFalse);
      expect(server.stored(uploadId(1)), bytes);
    },
  );

  test('the_upload_library_hashes_nothing_and_adds_no_package', () {
    final packages = <String>{};
    for (final file in Directory('lib/src/upload').listSync()) {
      if (file is! File || !file.path.endsWith('.dart')) continue;
      for (final match in RegExp(
        r'''^(?:import|export) 'package:([a-z_0-9]+)/''',
        multiLine: true,
      ).allMatches(file.readAsStringSync())) {
        packages.add(match.group(1)!);
      }
    }

    expect(packages, {'http', 'stube_api'});
  });
}
