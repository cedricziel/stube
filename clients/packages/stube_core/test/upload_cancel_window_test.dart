import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/fake_upload_server.dart';
import 'support/held_store.dart';
import 'support/manual_timers.dart';

final _hash = 'ab' * 32;

String _route(int n) => '/api/v1/uploads/${uploadId(n)}';

bool _check(Seen r) => r.path == '/api/v1/blobs/check';
bool _creation(Seen r) => r.method == 'POST' && r.path.endsWith('/uploads');
bool _head(Seen r) => r.method == 'HEAD';
bool _patch(Seen r) => r.method == 'PATCH';

http.StreamedResponse _failure() => http.StreamedResponse(
  Stream.value(
    utf8.encode(
      jsonEncode({'type': 'urn:stube:problem:x', 'title': 't', 'status': 500}),
    ),
  ),
  500,
  headers: {'content-type': 'application/problem+json'},
);

http.StreamedResponse _refusedToken() => http.StreamedResponse(
  Stream.value(
    utf8.encode(
      jsonEncode({
        'type': 'urn:stube:problem:unauthenticated',
        'title': 't',
        'status': 401,
      }),
    ),
  ),
  401,
  headers: {'content-type': 'application/problem+json'},
);

/// One request that the caller's cancel finds in flight, and what the call does with the
/// answer the transport still gives it.
class _Case {
  _Case(
    this.name,
    this.hold,
    this.expectInGrace, {
    this.size = 10,
    this.prepare,
    this.answer,
  });

  final String name;

  /// The request the test holds.
  final bool Function(Seen) hold;

  /// What the call returns when the answer comes inside the grace.
  final void Function(UploadResult) expectInGrace;

  final int size;

  /// Sets the server and the store up before the call.
  final void Function(FakeUploadServer, HeldStore)? prepare;

  /// The answer to give instead of the server's own.
  final http.StreamedResponse Function()? answer;
}

void _cancelled(UploadResult r) =>
    expect((r as UploadFailure).kind, UploadFailureKind.cancelled);

void _completed(UploadResult r) {
  expect(r, isA<UploadCompleted>());
  expect(r.stateCleanupFailed, isTrue, reason: 'the clear never started');
}

void _present(UploadResult r) {
  expect(r, isA<UploadAlreadyPresent>());
  expect(r.stateCleanupFailed, isTrue, reason: 'the clear never started');
}

/// A saved state that points at the first upload.
UploadState _atFirstUpload() => UploadState(
  blake3: _hash,
  size: 10,
  idempotencyKey: 'key',
  uploadPath: _route(1),
);

void main() {
  late FakeUploadServer server;
  late HeldStore store;
  late ManualTimers timers;
  late Completer<void> cancel;

  const grace = Duration(seconds: 5);
  final bounded = UploadTimeouts(
    request: Duration(seconds: 10),
    chunkBase: Duration(seconds: 10),
    abortGrace: Duration(seconds: 5),
  );

  Future<UploadResult> start(int size) =>
      ResumableUploader(
        client: StubeClient(
          baseUrl: Uri.parse('https://home.example.org'),
          bearerToken: () => 'tok',
          httpClient: server.client,
        ),
        store: store,
        chunkBytes: 10,
        newIdempotencyKey: () => 'key',
        timeouts: bounded,
        timers: timers.call,
      ).upload(
        itemKey: 'item',
        blake3: _hash,
        size: size,
        source: BytesSource(
          Uint8List.fromList(List.generate(size, (i) => i + 1)),
        ),
        cancel: cancel.future,
      );

  setUp(() {
    server = FakeUploadServer();
    store = HeldStore();
    timers = ManualTimers();
    cancel = Completer<void>();
  });

  final cases = [
    _Case(
      'a_presence_check_that_answers_present',
      _check,
      _present,
      prepare: (s, _) => s.present.add(_hash),
    ),
    _Case('a_presence_check_that_answers_absent', _check, _cancelled),
    _Case('a_creation_that_answers_created', _creation, _cancelled),
    _Case(
      'a_creation_replay_that_answers_with_the_completion',
      _creation,
      _completed,
      prepare: (s, _) => s.seed(
        uploadId(1),
        key: 'key',
        blake3: _hash,
        length: 10,
        stored: List.generate(10, (i) => i + 1),
        complete: true,
      ),
    ),
    _Case(
      'a_head_at_the_size_that_says_complete',
      _head,
      _cancelled,
      prepare: (s, st) {
        s.seed(
          uploadId(1),
          key: 'key',
          blake3: _hash,
          length: 10,
          stored: List.generate(10, (i) => i + 1),
          complete: true,
        );
        unawaited(st.save('item', _atFirstUpload()));
      },
    ),
    _Case(
      'a_head_at_a_partial_offset',
      _head,
      _cancelled,
      prepare: (s, st) {
        s.seed(
          uploadId(1),
          key: 'key',
          blake3: _hash,
          length: 10,
          stored: [1, 2, 3, 4],
        );
        unawaited(st.save('item', _atFirstUpload()));
      },
    ),
    _Case(
      'a_non_final_append_that_answers_no_content',
      _patch,
      _cancelled,
      size: 20,
    ),
    _Case(
      'a_final_append_that_answers_with_the_completion',
      _patch,
      _completed,
    ),
    _Case(
      'a_failure_answer_to_a_creation',
      _creation,
      _cancelled,
      answer: _failure,
    ),
    _Case(
      'a_refused_token_answer_to_a_creation',
      _creation,
      _cancelled,
      answer: _refusedToken,
    ),
    _Case(
      'a_failure_answer_to_an_append',
      _patch,
      _cancelled,
      answer: _failure,
    ),
  ];

  for (final c in cases) {
    group(c.name, () {
      /// Starts the call and holds the first request [c] names; the held request has been
      /// seen by the server when this returns.
      Future<(Future<UploadResult>, Completer<http.StreamedResponse?>)>
      begin() async {
        c.prepare?.call(server, store);
        await pumpEventQueue();
        final held = Completer<http.StreamedResponse?>();
        var taken = false;
        server.intercept = (r) {
          if (taken || !c.hold(r)) return null;
          taken = true;
          return held.future;
        };
        final done = start(c.size);
        await pumpEventQueue();
        expect(taken, isTrue, reason: 'the request is in flight');
        return (done, held);
      }

      test(
        'is_used_or_not_as_the_contract_says_when_it_comes_inside_the_grace',
        () async {
          final (done, held) = await begin();
          final writes = store.entered.length;
          final requests = server.seen.length;

          cancel.complete();
          await pumpEventQueue();
          held.complete(c.answer?.call());
          server.intercept = null;
          final result = await done;
          await timers.advance(bounded.request + grace);

          c.expectInGrace(result);
          expect(
            store.entered.skip(writes),
            isNot(anyOf(contains('clear'), contains('save-path'))),
            reason: 'no store step is started after the cancel',
          );
          expect(
            server.seen,
            hasLength(requests),
            reason: 'no request is sent after the cancel',
          );
        },
      );

      test('changes_nothing_when_it_comes_after_the_grace', () async {
        final (done, held) = await begin();

        cancel.complete();
        await timers.advance(grace);
        final result = await done;
        final writes = store.entered.length;
        final requests = server.seen.length;
        held.complete(c.answer?.call());
        server.intercept = null;
        await pumpEventQueue();
        await timers.advance(bounded.request + grace);

        _cancelled(result);
        expect(store.entered, hasLength(writes), reason: 'no store step');
        expect(server.seen, hasLength(requests), reason: 'no request');
        expect(timers.active, 0);
      });
    });
  }
}
