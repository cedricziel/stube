import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/backup/resource_staging.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/upload.dart';

/// BLAKE3 of the empty input and of `abc`.
const _emptyHash =
    'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262';
const _abcHash =
    '6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85';

const _gib = 1 << 30;
const _mib = 1 << 20;

void main() {
  late Directory directory;

  setUp(() => directory = Directory.systemTemp.createTempSync('staging_test'));
  tearDown(() => directory.deleteSync(recursive: true));

  Future<int> Function() free(int bytes) =>
      () async => bytes;

  List<FileSystemEntity> left() => directory.listSync();

  Future<StageResult> stage(
    Stream<List<int>> Function() open, {
    int? expectedSize,
    Future<int> Function()? freeBytes,
    Future<void>? cancel,
  }) => stageResource(
    open: open,
    directory: directory,
    freeBytes: freeBytes ?? free(100 * _gib),
    expectedSize: expectedSize,
    cancel: cancel,
  );

  group('the bytes', () {
    test('are_hashed_with_blake3_in_pieces_of_any_size', () async {
      final result = await stage(
        () => Stream.fromIterable([
          [0x61],
          <int>[],
          [0x62, 0x63],
        ]),
      );

      final staged = (result as Staged).resource;
      expect(staged.blake3, _abcHash);
      expect(staged.size, 3);
      expect(staged.file.readAsBytesSync(), [0x61, 0x62, 0x63]);
    });

    test(
      'an_empty_resource_is_a_zero_length_file_with_the_empty_hash',
      () async {
        final staged =
            ((await stage(() => const Stream.empty())) as Staged).resource;

        expect(staged.blake3, _emptyHash);
        expect(staged.size, 0);
        expect(staged.file.existsSync(), isTrue);
      },
    );

    test('original_bytes_are_unchanged_and_read_once', () async {
      final original = File(
        '${Directory.systemTemp.path}/original_${directory.hashCode}.bin',
      );
      addTearDown(() {
        if (original.existsSync()) original.deleteSync();
      });
      final bytes = Uint8List.fromList(List.generate(300000, (i) => i % 251));
      original.writeAsBytesSync(bytes);
      final modified = original.lastModifiedSync();
      var opened = 0;

      final staged = ((await stage(() {
        opened++;
        return original.openRead();
      }, expectedSize: bytes.length)) as Staged).resource;

      expect(opened, 1);
      expect(staged.file.readAsBytesSync(), bytes);
      expect(original.readAsBytesSync(), bytes);
      expect(original.lastModifiedSync(), modified);
      expect(staged.file.path, isNot(original.path));
    });
  });

  group('free space', () {
    test('low_free_space_marks_item_waiting', () async {
      var opened = false;
      final needed = 2 * 100 * _mib + _gib;

      final result = await stage(
        () {
          opened = true;
          return const Stream.empty();
        },
        expectedSize: 100 * _mib,
        freeBytes: free(needed - 1),
      );

      expect(result, isA<NotEnoughSpace>());
      result as NotEnoughSpace;
      expect(result.needed, needed);
      expect(result.free, needed - 1);
      expect(opened, isFalse, reason: 'nothing is read, so no download starts');
      expect(left(), isEmpty);
    });

    test('exactly_the_needed_space_is_enough', () async {
      final needed = 2 * 10 + _gib;
      final result = await stage(
        () => Stream.value(List.filled(10, 1)),
        expectedSize: 10,
        freeBytes: free(needed),
      );
      expect(result, isA<Staged>());
    });

    test('an_unknown_size_needs_at_least_the_reserve', () async {
      final result = await stage(
        () => const Stream.empty(),
        freeBytes: free(_gib - 1),
      );
      expect(result, isA<NotEnoughSpace>());
      expect((result as NotEnoughSpace).needed, _gib);
      expect(left(), isEmpty);
    });

    test(
      'space_running_out_while_copying_stops_and_removes_the_copy',
      () async {
        var asked = 0;
        final result = await stage(
          () => Stream.fromIterable(List.generate(40, (_) => Uint8List(_mib))),
          freeBytes: () async => ++asked == 1 ? 2 * _gib : _gib - 1,
        );

        expect(result, isA<NotEnoughSpace>());
        expect(left(), isEmpty);
      },
    );
  });

  group('the temporary file', () {
    test('temp_file_deleted_after_done', () async {
      final staged =
          ((await stage(() => Stream.value([1, 2, 3]))) as Staged).resource;
      expect(staged.file.existsSync(), isTrue);
      expect(staged.file.parent.path, directory.path);

      await staged.discard();
      expect(left(), isEmpty);
      await staged.discard();
      expect(left(), isEmpty);
    });

    test('a_failing_source_leaves_nothing_and_rethrows', () async {
      final controller = StreamController<List<int>>();
      addTearDown(controller.close);
      controller
        ..add([1, 2, 3])
        ..addError(StateError('platform'));

      await expectLater(
        stage(() => controller.stream),
        throwsA(isA<StateError>()),
      );
      expect(left(), isEmpty);
    });

    test('a_resource_that_differs_from_its_declared_size_is_refused', () async {
      for (final (declared, actual) in [(10, 11), (10, 9), (0, 1)]) {
        await expectLater(
          stage(
            () => Stream.value(List.filled(actual, 1)),
            expectedSize: declared,
          ),
          throwsA(isA<StagingSourceChanged>()),
          reason: '$declared vs $actual',
        );
        expect(left(), isEmpty, reason: '$declared vs $actual');
      }
    });
  });

  group('cancellation', () {
    test('cancelling_mid_copy_stops_reading_and_removes_the_copy', () async {
      final cancel = Completer<void>();
      var listening = false;
      final controller = StreamController<List<int>>(
        onListen: () => listening = true,
        onCancel: () => listening = false,
      );
      final pending = stage(() => controller.stream, cancel: cancel.future);
      controller.add([1, 2, 3]);
      await Future<void>.delayed(const Duration(milliseconds: 20));
      expect(listening, isTrue);

      cancel.complete();
      expect(await pending, isA<StageCancelled>());

      expect(listening, isFalse, reason: 'the source stream was cancelled');
      expect(left(), isEmpty);
      await controller.close();
    });

    test('cancelled_before_it_starts_reads_nothing', () async {
      var opened = false;
      final result = await stage(() {
        opened = true;
        return const Stream.empty();
      }, cancel: Future<void>.value());
      expect(result, isA<StageCancelled>());
      expect(opened, isFalse);
      expect(left(), isEmpty);
    });
  });

  group('the real uploader', () {
    test('upload_sends_no_repr_digest_and_the_files_exact_bytes', () async {
      final bytes = Uint8List.fromList(
        List.generate(5000, (i) => (i * 7) % 256),
      );
      final staged = ((await stage(
        () => Stream.value(bytes),
        expectedSize: bytes.length,
      )) as Staged).resource;
      final seen = <http.BaseRequest>[];
      final patched = BytesBuilder();
      const id = '00000000-0000-4000-8000-000000000001';
      final client = MockClient.streaming((request, body) async {
        seen.add(request);
        final data = await body.toBytes();
        final path = request.url.path;
        if (path == '/api/v1/blobs/check') {
          return http.StreamedResponse(
            Stream.value(
              utf8.encode(
                jsonEncode({
                  'present': <Object?>[],
                  'absent': [staged.blake3],
                }),
              ),
            ),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        if (request.method == 'POST') {
          return http.StreamedResponse(
            const Stream.empty(),
            201,
            headers: {
              'location': '/api/v1/uploads/$id',
              'upload-offset': '0',
              'upload-complete': '?0',
              'upload-limit': 'max-size=${bytes.length}, max-age=3600',
            },
          );
        }
        patched.add(data);
        return http.StreamedResponse(
          Stream.value(
            utf8.encode(
              jsonEncode({
                'upload_id': id,
                'blake3': staged.blake3,
                'sha256': 'aa' * 32,
                'size': bytes.length,
                'media_type': null,
                'claim_expires_at': '2031-01-01T00:00:00Z',
              }),
            ),
          ),
          201,
          headers: {
            'content-type': 'application/json',
            'location': '/api/v1/uploads/$id',
            'upload-offset': '${bytes.length}',
            'upload-complete': '?1',
          },
        );
      });
      final uploader = ResumableUploader(
        client: StubeClient(
          baseUrl: Uri.parse('https://home.example.org'),
          bearerToken: () => 'tok',
          httpClient: client,
        ),
        store: InMemoryUploadStateStore(),
        newIdempotencyKey: () => 'key',
      );

      final result = await uploader.upload(
        itemKey: 'item',
        blake3: staged.blake3,
        size: staged.size,
        source: staged.asUploadSource(),
      );

      expect(result, isA<UploadCompleted>());
      expect(patched.takeBytes(), bytes);
      final creation = seen.firstWhere(
        (r) => r.method == 'POST' && r.url.path == '/api/v1/uploads',
      );
      expect(creation.headers['stube-blake3'], staged.blake3);
      for (final request in seen) {
        final names = request.headers.keys.map((n) => n.toLowerCase());
        expect(names, isNot(contains('repr-digest')));
        expect(names, isNot(contains('content-digest')));
        expect(names, isNot(contains('want-repr-digest')));
      }
      await staged.discard();
      expect(left(), isEmpty);
    });

    test('the_upload_source_reads_any_range_of_the_file', () async {
      final staged = ((await stage(
        () => Stream.value([0, 1, 2, 3, 4, 5, 6, 7]),
      )) as Staged).resource;
      final source = staged.asUploadSource();

      expect(await source.open(2, 3).expand((c) => c).toList(), [2, 3, 4]);
      expect(await source.open(0, 0).expand((c) => c).toList(), isEmpty);
      expect(await source.open(5, 3).expand((c) => c).toList(), [5, 6, 7]);
    });
  });
}
