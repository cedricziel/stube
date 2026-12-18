import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/backup/resource_staging.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/hashing.dart';
import 'package:stube_core/upload.dart';

/// BLAKE3 of the empty input and of `abc`.
const _emptyHash =
    'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262';
const _abcHash =
    '6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85';

const _gib = 1 << 30;
const _mib = 1 << 20;

/// A future that counts how often anyone listens to it.
class _CountingFuture implements Future<void> {
  _CountingFuture(this._inner);

  final Future<void> _inner;
  var listens = 0;

  @override
  Future<R> then<R>(
    FutureOr<R> Function(void value) onValue, {
    Function? onError,
  }) {
    listens++;
    return _inner.then(onValue, onError: onError);
  }

  @override
  Future<void> catchError(
    Function onError, {
    bool Function(Object error)? test,
  }) {
    listens++;
    return _inner.catchError(onError, test: test);
  }

  @override
  Future<void> whenComplete(FutureOr<void> Function() action) {
    listens++;
    return _inner.whenComplete(action);
  }

  @override
  Stream<void> asStream() {
    listens++;
    return _inner.asStream();
  }

  @override
  Future<void> timeout(
    Duration timeLimit, {
    FutureOr<void> Function()? onTimeout,
  }) {
    listens++;
    return _inner.timeout(timeLimit, onTimeout: onTimeout);
  }
}

/// A sink the test holds: it keeps what it is given by reference until it is closed (as a
/// file consumer may), can hold a flush, and refuses a close while one is pending, as
/// `IOSink.close` does.
class _TestSink implements IOSink {
  _TestSink(this.file, {this.holdFlush = false});

  final File file;
  bool holdFlush;
  final added = <List<int>>[];
  final events = <String>[];
  final flushGate = Completer<void>();
  final flushStarted = Completer<void>();
  final _done = Completer<void>();
  var _flushPending = false;
  var closedWhileFlushing = false;

  void failWrites(Object error) => _done.completeError(error);

  @override
  Future<void> get done => _done.future;

  @override
  void add(List<int> data) {
    events.add('add');
    added.add(data);
  }

  @override
  Future<void> flush() {
    events.add('flush');
    if (!holdFlush) return Future.value();
    _flushPending = true;
    if (!flushStarted.isCompleted) flushStarted.complete();
    return flushGate.future.whenComplete(() => _flushPending = false);
  }

  @override
  Future<void> close() async {
    events.add('close');
    if (_flushPending) {
      closedWhileFlushing = true;
      throw StateError('close while a flush is pending');
    }
    file.writeAsBytesSync([for (final chunk in added) ...chunk]);
    if (!_done.isCompleted) _done.complete();
  }

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      throw UnimplementedError(invocation.memberName.toString());
}

/// A directory whose creation the test holds.
class _GatedDirectory implements Directory {
  _GatedDirectory(this._inner);

  final Directory _inner;
  final creating = Completer<void>();
  final gate = Completer<void>();

  @override
  String get path => _inner.path;

  @override
  Future<Directory> create({bool recursive = false}) async {
    creating.complete();
    await gate.future;
    return _inner.create(recursive: recursive);
  }

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      throw UnimplementedError(invocation.memberName.toString());
}

/// Keeps [item] in [into] and returns it, so a test can reach what staging was given.
T _keep<T>(List<T> into, T item) {
  into.add(item);
  return item;
}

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
      final taken = Completer<void>();
      final controller = StreamController<List<int>>(
        onListen: () => listening = true,
        onCancel: () => listening = false,
        // Staging resumes the source once it has taken the chunk.
        onResume: () => taken.complete(),
      );
      final pending = stage(() => controller.stream, cancel: cancel.future);
      controller.add([1, 2, 3]);
      await taken.future;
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

  group('unknown sizes are bounded by the space left', () {
    test('reserve_plus_n_free_takes_n_bytes_and_refuses_one_more', () async {
      const n = 100;
      final fits = await stage(
        () => Stream.value(List.filled(n, 1)),
        freeBytes: free(_gib + n),
      );
      expect(fits, isA<Staged>());
      await (fits as Staged).resource.discard();

      final over = await stage(
        () => Stream.value(List.filled(n + 1, 1)),
        freeBytes: free(_gib + n),
      );
      expect(over, isA<NotEnoughSpace>());
      expect(left(), isEmpty);
    });

    test(
      'a_chunk_larger_than_the_space_left_is_refused_before_it_is_written',
      () async {
        final result = await stage(
          () => Stream.value(Uint8List(17 * _mib)),
          freeBytes: free(_gib + _mib),
        );

        expect(result, isA<NotEnoughSpace>());
        expect(left(), isEmpty);
      },
    );

    test(
      'exactly_the_reserve_free_takes_no_byte_but_an_empty_resource',
      () async {
        expect(
          await stage(() => Stream.value([1]), freeBytes: free(_gib)),
          isA<NotEnoughSpace>(),
        );
        final empty = await stage(
          () => const Stream.empty(),
          freeBytes: free(_gib),
        );
        expect(empty, isA<Staged>());
        await (empty as Staged).resource.discard();
      },
    );

    test(
      'chunks_that_add_up_past_the_space_stop_at_the_chunk_that_crosses_it',
      () async {
        final result = await stage(
          () =>
              Stream.fromIterable([for (var i = 0; i < 12; i++) Uint8List(10)]),
          freeBytes: free(_gib + 100),
        );
        expect(result, isA<NotEnoughSpace>());
        expect(left(), isEmpty);
      },
    );
  });

  group('failures keep their cause and clean up', () {
    test('a_source_that_throws_when_opened_leaves_nothing', () async {
      await expectLater(
        stage(() => throw StateError('open')),
        throwsA(isA<StateError>()),
      );
      expect(left(), isEmpty);
    });

    test(
      'a_throwing_cancel_does_not_hide_the_failure_or_keep_the_copy',
      () async {
        final controller = StreamController<List<int>>(
          onCancel: () => throw StateError('cancel'),
        );
        addTearDown(() => controller.close().catchError((Object _) {}));
        controller.add(List.filled(11, 1));

        await expectLater(
          stage(() => controller.stream, expectedSize: 10),
          throwsA(isA<StagingSourceChanged>()),
        );
        expect(left(), isEmpty);
      },
    );

    test('a_throwing_cancel_still_returns_cancelled_and_cleans_up', () async {
      final cancel = Completer<void>();
      final taken = Completer<void>();
      final controller = StreamController<List<int>>(
        onCancel: () => throw StateError('cancel'),
        onResume: () => taken.complete(),
      );
      addTearDown(() => controller.close().catchError((Object _) {}));
      final pending = stage(() => controller.stream, cancel: cancel.future);
      controller.add([1, 2, 3]);
      await taken.future;

      cancel.complete();
      expect(await pending, isA<StageCancelled>());
      expect(left(), isEmpty);
    });
  });

  group('cancellation costs nothing per chunk', () {
    test('many_tiny_chunks_listen_to_the_cancel_future_once', () async {
      final cancel = _CountingFuture(Completer<void>().future);
      const chunks = 5000;

      final result = await stage(
        () => Stream.fromIterable(List.generate(chunks, (i) => [i % 256])),
        cancel: cancel,
      );

      expect((result as Staged).resource.size, chunks);
      expect(cancel.listens, lessThanOrEqualTo(1));
      await result.resource.discard();
    });

    test('a_stalled_source_is_cancelled_after_many_chunks', () async {
      final cancel = Completer<void>();
      final stalled = Completer<void>();
      Stream<List<int>> manyThenStall() async* {
        for (var i = 0; i < 2000; i++) {
          yield [i % 256];
        }
        // Reached only once staging has taken the last chunk and resumed the source.
        stalled.complete();
        await Completer<void>().future;
      }

      final pending = stage(manyThenStall, cancel: cancel.future);
      await stalled.future;

      cancel.complete();
      expect(await pending, isA<StageCancelled>());
      expect(left(), isEmpty);
    });

    test(
      'a_cancel_that_arrives_as_the_source_ends_is_cancelled_and_clean',
      () async {
        final cancel = Completer<void>();
        Stream<List<int>> endsWithCancel() async* {
          yield [1, 2, 3];
          cancel.complete();
        }

        final result = await stage(endsWithCancel, cancel: cancel.future);

        expect(result, isA<StageCancelled>());
        expect(left(), isEmpty);
      },
    );
  });

  group('cancellation and failure points', () {
    test('cancel_during_the_first_probe_never_opens_the_source', () async {
      final probe = Completer<int>();
      final cancel = Completer<void>();
      var opened = 0;
      final pending = stage(
        () {
          opened++;
          return const Stream.empty();
        },
        freeBytes: () => probe.future,
        cancel: cancel.future,
      );

      cancel.complete();
      expect(await pending, isA<StageCancelled>());
      // The probe answers, or fails, after nobody is waiting for it.
      probe.completeError(StateError('late'));
      await Future<void>.delayed(Duration.zero);

      expect(opened, 0);
      expect(left(), isEmpty);
    });

    test('a_cancel_that_fails_fails_the_copy_and_cleans_up', () async {
      final cancel = Completer<void>();
      var listening = false;
      final taken = Completer<void>();
      final controller = StreamController<List<int>>(
        onListen: () => listening = true,
        onCancel: () => listening = false,
        onResume: () => taken.complete(),
      );
      addTearDown(controller.close);
      final pending = stage(() => controller.stream, cancel: cancel.future);
      controller.add([1]);
      await taken.future;

      cancel.completeError(StateError('cancel failed'));

      await expectLater(pending, throwsA(isA<StateError>()));
      expect(listening, isFalse);
      expect(left(), isEmpty);
    });

    test('a_cancel_error_after_the_copy_is_done_is_consumed', () async {
      final cancel = Completer<void>();
      final result = await stage(
        () => Stream.value([1, 2, 3]),
        cancel: cancel.future,
      );

      cancel.completeError(StateError('too late'));
      await Future<void>.delayed(Duration.zero);

      expect(result, isA<Staged>());
      await (result as Staged).resource.discard();
    });

    test('cancel_while_the_directory_is_created_opens_no_source', () async {
      final gated = _GatedDirectory(directory);
      final cancel = Completer<void>();
      var opened = 0;
      final pending = stageResource(
        open: () {
          opened++;
          return const Stream.empty();
        },
        directory: gated,
        freeBytes: free(100 * _gib),
        cancel: cancel.future,
      );
      await gated.creating.future;

      cancel.complete();
      gated.gate.complete();

      expect(await pending, isA<StageCancelled>());
      expect(opened, 0);
      expect(left(), isEmpty);
    });

    test('a_write_error_while_the_source_is_stalled_is_reported', () async {
      final sinks = <_TestSink>[];
      final listening = Completer<void>();
      var cancelled = false;
      final controller = StreamController<List<int>>(
        onListen: listening.complete,
        onCancel: () => cancelled = true,
      );
      addTearDown(controller.close);
      final pending = stageResource(
        open: () => controller.stream,
        directory: directory,
        freeBytes: free(100 * _gib),
        openSink: (file) => _keep(sinks, _TestSink(file)),
      );
      await listening.future;

      while (sinks.isEmpty) {
        await Future<void>.delayed(Duration.zero);
      }
      sinks.single.failWrites(StateError('disk'));

      await expectLater(pending, throwsA(isA<StateError>()));
      expect(cancelled, isTrue);
      expect(left(), isEmpty);
    });

    test('a_source_whose_teardown_never_ends_does_not_hold_the_copy', () async {
      final cancel = Completer<void>();
      final taken = Completer<void>();
      final controller = StreamController<List<int>>(
        onCancel: () => Completer<void>().future,
        onResume: () => taken.complete(),
      );
      addTearDown(() => unawaited(controller.close()));
      final pending = stage(() => controller.stream, cancel: cancel.future);
      controller.add([1, 2, 3]);
      await taken.future;

      cancel.complete();

      expect(await pending, isA<StageCancelled>());
      expect(left(), isEmpty);
    });
  });

  group('space at the end and on rejection', () {
    test('a_copy_that_leaves_less_than_the_reserve_is_not_returned', () async {
      var probes = 0;
      final result = await stage(
        () => Stream.value([1, 2, 3]),
        freeBytes: () async => ++probes == 1 ? 100 * _gib : _gib - 1,
      );

      expect(result, isA<NotEnoughSpace>());
      expect((result as NotEnoughSpace).free, _gib - 1);
      expect(result.needed, _gib);
      expect(left(), isEmpty);
    });

    test(
      'a_refused_chunk_reports_its_own_need_against_the_space_it_had',
      () async {
        final result = await stage(
          () => Stream.fromIterable([List.filled(80, 1), List.filled(30, 2)]),
          freeBytes: free(_gib + 100),
        );

        expect(result, isA<NotEnoughSpace>());
        expect((result as NotEnoughSpace).needed, _gib + 30);
        expect(result.free, _gib + 20);
        expect(left(), isEmpty);
      },
    );
  });

  group('one snapshot of every chunk', () {
    test(
      'a_source_that_reuses_its_buffer_cannot_split_file_and_hash',
      () async {
        final buffer = Uint8List(3);
        Stream<List<int>> reusing() async* {
          for (final value in [1, 2, 3]) {
            buffer.fillRange(0, 3, value);
            yield buffer;
          }
        }

        final sinks = <_TestSink>[];
        final result = await stageResource(
          open: reusing,
          directory: directory,
          freeBytes: free(100 * _gib),
          openSink: (file) => _keep(sinks, _TestSink(file)),
        );

        final expected = [1, 1, 1, 2, 2, 2, 3, 3, 3];
        final staged = (result as Staged).resource;
        expect(staged.file.readAsBytesSync(), expected);
        expect(staged.blake3, (Blake3Hasher()..update(expected)).finalizeHex());
        expect(
          sinks.single.added.every((chunk) => !identical(chunk, buffer)),
          isTrue,
        );
        await staged.discard();
      },
    );
  });

  group('cleanup waits for an active flush', () {
    test(
      'cancel_during_the_final_flush_closes_only_after_it_settles',
      () async {
        final cancel = Completer<void>();
        final sinks = <_TestSink>[];
        final pending = stageResource(
          open: () => Stream.value([1, 2, 3]),
          directory: directory,
          freeBytes: free(100 * _gib),
          cancel: cancel.future,
          openSink: (file) => _keep(sinks, _TestSink(file, holdFlush: true)),
        );
        while (sinks.isEmpty) {
          await Future<void>.delayed(Duration.zero);
        }
        await sinks.single.flushStarted.future;

        cancel.complete();
        var settled = false;
        unawaited(pending.whenComplete(() => settled = true));
        await Future<void>.delayed(Duration.zero);
        await Future<void>.delayed(Duration.zero);
        expect(settled, isFalse, reason: 'the flush is still pending');
        expect(sinks.single.events, isNot(contains('close')));

        sinks.single.flushGate.complete();

        expect(await pending, isA<StageCancelled>());
        expect(sinks.single.closedWhileFlushing, isFalse);
        expect(sinks.single.events.last, 'close');
        expect(left(), isEmpty);
      },
    );

    test(
      'cancel_during_a_periodic_flush_closes_only_after_it_settles',
      () async {
        final cancel = Completer<void>();
        final sinks = <_TestSink>[];
        final chunk = List.filled(4 * _mib, 7);
        final pending = stageResource(
          open: () => Stream.fromIterable([chunk, chunk, chunk, chunk, chunk]),
          directory: directory,
          freeBytes: free(100 * _gib),
          cancel: cancel.future,
          openSink: (file) => _keep(sinks, _TestSink(file, holdFlush: true)),
        );
        while (sinks.isEmpty) {
          await Future<void>.delayed(Duration.zero);
        }
        await sinks.single.flushStarted.future;

        cancel.complete();
        await Future<void>.delayed(Duration.zero);
        expect(sinks.single.events, isNot(contains('close')));
        sinks.single.flushGate.complete();

        expect(await pending, isA<StageCancelled>());
        expect(sinks.single.closedWhileFlushing, isFalse);
        expect(left(), isEmpty);
      },
    );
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
        if (request.method != 'PATCH' || path != '/api/v1/uploads/$id') {
          return http.StreamedResponse(const Stream.empty(), 405);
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
