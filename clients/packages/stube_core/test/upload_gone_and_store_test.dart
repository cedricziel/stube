import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/fake_upload_server.dart';

const _sentinel = 'SENTINEL-9b2e';
final _hash = 'ab' * 32;
final _bytes = Uint8List.fromList(List.generate(10, (i) => i + 1));

class _Leak implements Exception {
  final message = _sentinel;

  @override
  String toString() => '_Leak($_sentinel)';
}

/// How a store call fails: it throws at once, or hands back a rejected future.
enum _Shape {
  thrown,
  rejected;

  Future<T> fail<T>() =>
      this == thrown ? throw _Leak() : Future<T>.error(_Leak());
}

/// A store whose [failing] calls (`load`, `save1`, `save2`, `clear`) fail in [shape].
class _Store extends InMemoryUploadStateStore {
  _Store(this.shape, this.failing);

  final _Shape shape;
  final Set<String> failing;
  var _saves = 0;

  @override
  Future<UploadState?> load(String itemKey) =>
      failing.contains('load') ? shape.fail() : super.load(itemKey);

  @override
  Future<void> save(String itemKey, UploadState state) =>
      failing.contains('save${++_saves}')
      ? shape.fail()
      : super.save(itemKey, state);

  @override
  Future<void> clear(String itemKey) =>
      failing.contains('clear') ? shape.fail() : super.clear(itemKey);
}

String _route(int n) => '/api/v1/uploads/${uploadId(n)}';

http.StreamedResponse _problem(int status, String type) =>
    http.StreamedResponse(
      Stream.value(
        utf8.encode(jsonEncode({'type': type, 'title': 't', 'status': status})),
      ),
      status,
      headers: {'content-type': 'application/problem+json'},
    );

void main() {
  late FakeUploadServer server;
  late BytesSource source;
  var keys = 0;

  ResumableUploader uploader(UploadStateStore store) => ResumableUploader(
    client: StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: server.client,
    ),
    store: store,
    chunkBytes: 4,
    newIdempotencyKey: () => 'key-${++keys}',
  );

  Future<UploadResult> run(UploadStateStore store) =>
      uploader(store)
          .upload(itemKey: 'item', blake3: _hash, size: 10, source: source);

  Future<void> saved(
    UploadStateStore store, {
    String key = 'k',
    String? path,
  }) => store.save(
    'item',
    UploadState(blake3: _hash, size: 10, idempotencyKey: key, uploadPath: path),
  );

  setUp(() {
    keys = 0;
    server = FakeUploadServer();
    source = BytesSource(_bytes);
  });

  group('a gone upload', () {
    for (final status in [404, 410]) {
      test(
        'a_saved_upload_gone_with_${status}_is_replaced_by_one_creation_under_a_new_key',
        () async {
          final store = InMemoryUploadStateStore();
          server.forget(uploadId(7), status: status);
          await saved(store, key: 'old-key', path: _route(7));

          final result = await run(store);

          expect(result, isA<UploadCompleted>());
          expect(
            server.requests('POST').last.headers['idempotency-key'],
            'key-1',
          );
          expect(
            server.seen.where((r) => r.path.contains(uploadId(7))),
            hasLength(1),
            reason: 'only the HEAD that found it gone',
          );
          expect(
            server.seen.map((r) => r.headers['idempotency-key']),
            isNot(contains('old-key')),
          );
        },
      );
    }

    test('a_second_404_in_one_call_is_terminal_after_exactly_one_restart_and_clears_the_state', () async {
      final store = InMemoryUploadStateStore();
      server.intercept = (r) => r.method == 'PATCH'
          ? _problem(404, 'urn:stube:problem:not-found')
          : null;

      final result = await run(store);

      expect((result as UploadFailure).kind, UploadFailureKind.uploadGone);
      expect(
        server.requests('POST').where((r) => r.path.endsWith('/uploads')),
        hasLength(2),
        reason: 'one fresh creation, not more',
      );
      expect(await store.load('item'), isNull);
    });

    for (final shape in _Shape.values) {
      test(
        'a_gone_upload_that_cannot_be_cleared_returns_state_unavailable_with_a_gone_cause_and_sends_no_creation_${shape.name}',
        () async {
          final store = _Store(shape, {'clear'});
          await saved(store, key: 'old-key', path: _route(7));

          final result = await run(store);

          expect(
            (result as UploadFailure).kind,
            UploadFailureKind.stateUnavailable,
          );
          expect((result as UploadFailed).cause, UploadFailureKind.uploadGone);
          expect(result.retryable, isTrue);
          expect(result.stateCleanupFailed, isTrue);
          expect('$result', isNot(contains(_sentinel)));
          expect(
            server.requests('POST').where((r) => r.path.endsWith('/uploads')),
            isEmpty,
          );
          expect(server.requests('PATCH'), isEmpty);
        },
      );
    }

    for (final shape in _Shape.values) {
      test(
        'a_failed_save_of_the_fresh_key_after_a_gone_upload_sends_no_creation_${shape.name}',
        () async {
          final store = _Store(shape, {});
          await saved(store, key: 'old-key', path: _route(7));
          store.failing.add('save2');

          final result = await run(store);

          expect(
            (result as UploadFailure).kind,
            UploadFailureKind.stateUnavailable,
          );
          expect((result as UploadFailed).cause, UploadFailureKind.uploadGone);
          expect(result.retryable, isTrue);
          expect('$result', isNot(contains(_sentinel)));
          expect(
            server.requests('POST').where((r) => r.path.endsWith('/uploads')),
            isEmpty,
            reason: 'no creation under the old or a new key',
          );
          expect(await store.load('item'), isNull, reason: 'old state is gone');
        },
      );
    }

    test('a_failed_creation_replay_answers_the_stored_problem_and_discards_the_state', () async {
      final store = InMemoryUploadStateStore();
      server.failCreation('saved-key', 422, 'urn:stube:problem:validation');
      await saved(store, key: 'saved-key');

      final result = await run(store);

      expect(result, isA<UploadServerFailure>());
      expect((result as UploadServerFailure).status, 422);
      expect(await store.load('item'), isNull);
      expect(await run(store), isA<UploadCompleted>());
      expect(server.requests('POST').last.headers['idempotency-key'], 'key-1');
    });
  });

  group('store failures, thrown or rejected', () {
    for (final shape in _Shape.values) {
      void expectClean(UploadResult result) {
        expect('$result', isNot(contains(_sentinel)));
        if (result is UploadFailure) {
          expect(result.kind, isNot(UploadFailureKind.contractViolation));
        }
      }

      test('load_fails_before_any_request_${shape.name}', () async {
        final result = await run(_Store(shape, {'load'}));

        expect(
          (result as UploadFailure).kind,
          UploadFailureKind.stateUnavailable,
        );
        expect(server.seen, isEmpty);
        expectClean(result);
      });

      test(
        'save_before_the_creation_sends_no_creation_${shape.name}',
        () async {
          final result = await run(_Store(shape, {'save1'}));

          expect(
            (result as UploadFailure).kind,
            UploadFailureKind.stateUnavailable,
          );
          expect(
            server.requests('POST').where((r) => r.path.endsWith('/uploads')),
            isEmpty,
          );
          expectClean(result);
        },
      );

      test('save_before_the_append_sends_no_append_${shape.name}', () async {
        final result = await run(_Store(shape, {'save2'}));

        expect(
          (result as UploadFailure).kind,
          UploadFailureKind.stateUnavailable,
        );
        expect(server.requests('PATCH'), isEmpty);
        expect(server.requests('HEAD'), isEmpty);
        expectClean(result);
      });

      test('clear_after_completion_still_completes_${shape.name}', () async {
        final result = await run(_Store(shape, {'clear'}));

        expect(result, isA<UploadCompleted>());
        expect(result.stateCleanupFailed, isTrue);
        expectClean(result);
      });

      test(
        'clear_after_a_present_check_still_reports_present_${shape.name}',
        () async {
          server.present.add(_hash);

          final result = await run(_Store(shape, {'clear'}));

          expect(result, isA<UploadAlreadyPresent>());
          expect(result.stateCleanupFailed, isTrue);
          expectClean(result);
        },
      );

      test(
        'clear_on_a_stop_path_keeps_the_original_failure_${shape.name}',
        () async {
          server.intercept = (r) =>
              r.method == 'POST' && r.path.endsWith('/uploads')
              ? _problem(413, 'about:blank')
              : null;

          final result = await run(_Store(shape, {'clear'}));

          expect(
            (result as UploadFailure).kind,
            UploadFailureKind.payloadTooLarge,
          );
          expect(result.stateCleanupFailed, isTrue);
          expectClean(result);
        },
      );
    }
  });
}
