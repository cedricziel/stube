import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/fake_upload_server.dart';

const _sentinel = 'SENTINEL-4f1c';
final _hash = 'ab' * 32;
final _bytes = Uint8List.fromList(List.generate(10, (i) => i + 1));

/// An error whose every rendering carries the sentinel.
class _Leak implements Exception {
  final message = _sentinel;
  final data = _sentinel;

  @override
  String toString() => '_Leak($_sentinel)';
}

/// A store that throws on the named operation: `load`, `clear` or `save` (the [n]th, from 1).
class _FailingStore extends InMemoryUploadStateStore {
  _FailingStore({this.failLoad = false, this.failClear = false, this.failSave});

  final bool failLoad;
  final bool failClear;
  final int? failSave;
  var _saves = 0;

  @override
  Future<UploadState?> load(String itemKey) =>
      failLoad ? throw _Leak() : super.load(itemKey);

  @override
  Future<void> save(String itemKey, UploadState state) =>
      ++_saves == failSave ? throw _Leak() : super.save(itemKey, state);

  @override
  Future<void> clear(String itemKey) =>
      failClear ? throw _Leak() : super.clear(itemKey);
}

String _route(int n) => '/api/v1/uploads/${uploadId(n)}';

void main() {
  late FakeUploadServer server;
  late BytesSource source;

  ResumableUploader uploader(UploadStateStore store, {http.Client? client}) =>
      ResumableUploader(
        client: StubeClient(
          baseUrl: Uri.parse('https://home.example.org'),
          bearerToken: () => 'tok',
          httpClient: client ?? server.client,
        ),
        store: store,
        chunkBytes: 4,
        newIdempotencyKey: () => 'key',
      );

  Future<UploadResult> run(UploadStateStore store) =>
      uploader(store)
          .upload(itemKey: 'item', blake3: _hash, size: 10, source: source);

  void expectNoLeak(UploadResult result) {
    expect('$result', isNot(contains(_sentinel)));
    if (result is UploadFailure) {
      expect('${result.kind}', isNot(contains(_sentinel)));
    }
  }

  setUp(() {
    server = FakeUploadServer();
    source = BytesSource(_bytes);
  });

  group('a store that throws', () {
    test('a_failed_load_sends_nothing', () async {
      final result = await run(_FailingStore(failLoad: true));

      expect(
        (result as UploadFailure).kind,
        UploadFailureKind.stateUnavailable,
      );
      expect(result.retryable, isTrue);
      expect(server.seen, isEmpty);
      expectNoLeak(result);
    });

    test('a_failed_save_of_the_key_sends_no_creation', () async {
      final result = await run(_FailingStore(failSave: 1));

      expect(
        (result as UploadFailure).kind,
        UploadFailureKind.stateUnavailable,
      );
      expect(
        server.requests('POST').where((r) => r.path.endsWith('/uploads')),
        isEmpty,
      );
      expect(server.requests('PATCH'), isEmpty);
      expectNoLeak(result);
    });

    test('a_failed_save_of_the_path_sends_no_append', () async {
      final result = await run(_FailingStore(failSave: 2));

      expect(
        (result as UploadFailure).kind,
        UploadFailureKind.stateUnavailable,
      );
      expect(
        server.requests('POST').where((r) => r.path.endsWith('/uploads')),
        hasLength(1),
      );
      expect(server.requests('PATCH'), isEmpty);
      expect(server.requests('HEAD'), isEmpty);
      expectNoLeak(result);
    });

    test('a_failed_clear_after_completion_still_completes', () async {
      final failing = _FailingStore(failClear: true);

      final result = await run(failing);

      expect(result, isA<UploadCompleted>());
      expect(result.stateCleanupFailed, isTrue);
      expectNoLeak(result);
      expect(
        await failing.load('item'),
        isNotNull,
        reason: 'the saved state remains',
      );
    });

    test(
      'the_state_a_failed_clear_left_is_answered_by_the_completed_replay',
      () async {
        final failing = _FailingStore(failClear: true);
        await run(failing);
        final next = BytesSource(_bytes);

        final result = await uploader(failing)
            .upload(itemKey: 'item', blake3: _hash, size: 10, source: next);

        expect(result, isA<UploadCompleted>());
        expect(
          next.opens,
          isEmpty,
          reason: 'the empty closing append has nothing to read',
        );
        expect(server.requests('PATCH').last.body, isEmpty);
      },
    );

    test(
      'a_failed_clear_after_a_present_check_still_reports_present',
      () async {
        server.present.add(_hash);

        final result = await run(_FailingStore(failClear: true));

        expect(result, isA<UploadAlreadyPresent>());
        expect(result.stateCleanupFailed, isTrue);
        expectNoLeak(result);
      },
    );

    test('a_failed_clear_on_a_stop_path_keeps_the_original_failure', () async {
      server.intercept = (r) =>
          r.method == 'POST' && r.path.endsWith('/uploads')
          ? http.StreamedResponse(
              Stream.value(
                utf8.encode(
                  jsonEncode({
                    'type': 'about:blank',
                    'title': 't',
                    'status': 413,
                  }),
                ),
              ),
              413,
              headers: {'content-type': 'application/problem+json'},
            )
          : null;

      final result = await run(_FailingStore(failClear: true));

      expect((result as UploadFailure).kind, UploadFailureKind.payloadTooLarge);
      expect(result.stateCleanupFailed, isTrue);
      expect(result.retryable, isFalse);
      expectNoLeak(result);
    });
  });

  group('resumed limits', () {
    Future<void> saved(InMemoryUploadStateStore store) => store.save(
      'item',
      UploadState(
        blake3: _hash,
        size: 10,
        idempotencyKey: 'k',
        uploadPath: _route(1),
      ),
    );

    http.StreamedResponse head(String? limit) => http.StreamedResponse(
      const Stream.empty(),
      204,
      headers: {
        'upload-offset': '4',
        'upload-complete': '?0',
        'upload-length': '10',
        'cache-control': 'no-store',
        'upload-limit': ?limit,
      },
    );

    test('a_resumed_head_with_a_bad_limit_sends_no_append', () async {
      for (final limit in <String?>[
        'max-age=60',
        'max-size=10, max-size=10',
        'max-size=9',
        'max-size=x',
        'max-size=10, max-append-size=0',
        'max-size=10, max-append-size=3, max-append-size=3',
        'max-size=10, min-append-size=5, max-append-size=4',
      ]) {
        server = FakeUploadServer()
          ..intercept = (r) => r.method == 'HEAD' ? head(limit) : null;
        final store = InMemoryUploadStateStore();
        await saved(store);

        final result = await run(store);

        expect(
          (result as UploadFailure).kind,
          UploadFailureKind.contractViolation,
          reason: '$limit',
        );
        expect(server.requests('PATCH'), isEmpty, reason: '$limit');
      }
    });

    test('a_resumed_head_with_valid_limits_resumes', () async {
      server.seed(
        uploadId(1),
        key: 'k',
        blake3: _hash,
        length: 10,
        stored: _bytes.sublist(0, 4),
      );
      final store = InMemoryUploadStateStore();
      await saved(store);

      final result = await run(store);

      expect(result, isA<UploadCompleted>());
      expect(server.requests('PATCH').map((p) => p.headers['upload-offset']), [
        '4',
        '8',
      ]);
    });

    test('a_resumed_head_honors_its_append_sizes', () async {
      server
        ..limitExtra = ', max-append-size=3'
        ..seed(
          uploadId(1),
          key: 'k',
          blake3: _hash,
          length: 10,
          stored: _bytes.sublist(0, 4),
        );
      final store = InMemoryUploadStateStore();
      await saved(store);

      await run(store);

      expect(server.requests('PATCH').map((p) => p.body.length), [3, 3]);
    });
  });

  group('transport errors', () {
    Future<UploadResult> failWith(Object error) {
      server.intercept = (_) => throw error;
      return run(InMemoryUploadStateStore());
    }

    test(
      'socket_http_and_other_io_failures_are_a_retryable_network_failure',
      () async {
        for (final error in <Object>[
          SocketException(_sentinel),
          HttpException(_sentinel),
          FileSystemException(_sentinel),
          http.ClientException(_sentinel),
          TimeoutException(_sentinel),
        ]) {
          final result = await failWith(error);

          expect(
            (result as UploadFailure).kind,
            UploadFailureKind.network,
            reason: '$error',
          );
          expect(result.retryable, isTrue, reason: '$error');
          expectNoLeak(result);
        }
      },
    );

    test('tls_failures_are_a_typed_failure_a_retry_will_not_mend', () async {
      for (final error in <Object>[
        HandshakeException(_sentinel),
        const CertificateException(_sentinel),
        TlsException(_sentinel),
      ]) {
        final result = await failWith(error);

        expect(
          (result as UploadFailure).kind,
          UploadFailureKind.transportSecurity,
          reason: '$error',
        );
        expect(result.retryable, isFalse, reason: '$error');
        expectNoLeak(result);
      }
    });

    test('an_unknown_error_is_typed_without_its_text', () async {
      final result = await failWith(StateError(_sentinel));

      expect(
        (result as UploadFailure).kind,
        UploadFailureKind.contractViolation,
      );
      expectNoLeak(result);
    });

    test('a_tls_failure_on_an_append_is_typed_and_keeps_the_state', () async {
      server.intercept = (r) =>
          r.method == 'PATCH' ? throw HandshakeException(_sentinel) : null;
      final store = InMemoryUploadStateStore();

      final result = await run(store);

      expect(
        (result as UploadFailure).kind,
        UploadFailureKind.transportSecurity,
      );
      expect((await store.load('item'))!.uploadPath, _route(1));
    });
  });
}
