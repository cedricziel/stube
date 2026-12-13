import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/abort_aware_client.dart';
import 'support/fake_upload_server.dart';
import 'support/held_store.dart';

final _hash = 'ab' * 32;
final _bytes = Uint8List.fromList(List.generate(10, (i) => i + 1));

String _route(int n) => '/api/v1/uploads/${uploadId(n)}';

bool _creation(Seen r) => r.method == 'POST' && r.path.endsWith('/uploads');

UploadState _saved({String? path, String? hash}) => UploadState(
  blake3: hash ?? _hash,
  size: 10,
  idempotencyKey: 'k',
  uploadPath: path,
);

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
  late HeldStore store;
  late BytesSource source;
  var keys = 0;

  final tiny = UploadTimeouts(store: Duration(milliseconds: 30));

  ResumableUploader uploader([UploadTimeouts? timeouts]) => ResumableUploader(
    client: StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: AbortAwareClient(server.client),
    ),
    store: store,
    chunkBytes: 10,
    newIdempotencyKey: () => 'key-${++keys}',
    timeouts: timeouts ?? tiny,
  );

  Future<UploadResult> run({UploadTimeouts? timeouts, Future<void>? cancel}) =>
      uploader(timeouts).upload(
        itemKey: 'item',
        blake3: _hash,
        size: 10,
        source: source,
        cancel: cancel,
      );

  setUp(() {
    server = FakeUploadServer();
    store = HeldStore();
    source = BytesSource(_bytes);
    keys = 0;
  });

  group('stateCleanupFailed', () {
    // How the clear goes: it works, the store throws, or it never answers.
    for (final outcome in ['works', 'throws', 'hangs']) {
      final expected = outcome != 'works';

      void setClear() {
        if (outcome == 'throws') store.failing.add('clear');
        if (outcome == 'hangs') store.held.add('clear');
      }

      test('is_${expected}_for_a_completion_when_the_clear_$outcome', () async {
        setClear();

        final result = await run();

        expect(result, isA<UploadCompleted>());
        expect(result.stateCleanupFailed, expected);
      });

      test(
        'is_${expected}_for_a_present_blob_when_the_clear_$outcome',
        () async {
          server.present.add(_hash);
          setClear();

          final result = await run();

          expect(result, isA<UploadAlreadyPresent>());
          expect(result.stateCleanupFailed, expected);
        },
      );

      test(
        'is_${expected}_for_a_stop_that_clears_when_the_clear_$outcome',
        () async {
          await store.save('item', _saved(path: _route(1)));
          server.intercept = (r) => r.method == 'HEAD'
              ? _problem(422, 'urn:stube:problem:blobs:digest-mismatch')
              : null;
          setClear();

          final result = await run();

          expect(
            (result as UploadFailure).kind,
            UploadFailureKind.digestMismatch,
          );
          expect(result.stateCleanupFailed, expected);
        },
      );

      test(
        'is_${expected}_for_a_gone_restart_when_the_clear_$outcome',
        () async {
          await store.save('item', _saved(path: _route(1)));
          server.forget(uploadId(1));
          setClear();

          final result = await run();

          if (expected) {
            expect(
              (result as UploadFailure).kind,
              UploadFailureKind.stateUnavailable,
            );
            expect(result.stateCleanupFailed, isTrue);
            expect(server.seen.where(_creation), isEmpty);
          } else {
            expect(result, isA<UploadCompleted>());
            expect(result.stateCleanupFailed, isFalse);
          }
        },
      );
    }

    test(
      'is_true_when_the_cancel_comes_before_the_clear_of_a_present_blob_starts',
      () async {
        await store.save('item', _saved(path: _route(1)));
        final cancel = Completer<void>();
        server.intercept = (r) {
          if (r.path != '/api/v1/blobs/check') return null;
          // The cancel arrives with the last event of the answer: after the answer is
          // complete, before the call clears.
          Stream<List<int>> body() async* {
            yield utf8.encode(
              jsonEncode({
                'present': [
                  {'blake3': _hash, 'expires_at': '2030-01-02T03:04:05Z'},
                ],
                'absent': <String>[],
              }),
            );
            cancel.complete();
          }

          return http.StreamedResponse(
            body(),
            200,
            headers: {'content-type': 'application/json'},
          );
        };

        final result = await run(cancel: cancel.future);

        expect(result, isA<UploadAlreadyPresent>());
        expect(
          result.stateCleanupFailed,
          isTrue,
          reason: 'the clear never started',
        );
        expect(store.entered, isNot(contains('clear')));
        expect(
          await store.load('item'),
          isNotNull,
          reason: 'the state is kept',
        );
      },
    );
  });
}
