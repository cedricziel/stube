import 'dart:async';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/abort_aware_client.dart';
import 'support/fake_upload_server.dart';

final _hash = 'ab' * 32;
final _bytes = Uint8List.fromList(List.generate(10, (i) => i + 1));

String _route(int n) => '/api/v1/uploads/${uploadId(n)}';

bool _check(Seen r) => r.path == '/api/v1/blobs/check';

bool _creation(Seen r) => r.method == 'POST' && r.path.endsWith('/uploads');

/// A response that never comes.
Future<http.StreamedResponse> _hang() =>
    Completer<http.StreamedResponse>().future;

UploadState _saved([String? path]) =>
    UploadState(blake3: _hash, size: 10, idempotencyKey: 'k', uploadPath: path);

/// A store whose operations can be held (`load`, `save-key`, `save-path`, `clear`): a held
/// one is entered, tells so and waits for its gate, then does its work.
class _Store extends InMemoryUploadStateStore {
  final held = <String>{};
  final gates = <String, Completer<void>>{};
  final entered = <String>[];
  final onEnter = <String, void Function()>{};

  Future<void> _enter(String op) async {
    entered.add(op);
    onEnter[op]?.call();
    if (held.contains(op)) {
      await (gates[op] ??= Completer<void>()).future;
    }
  }

  void release(String op) {
    held.remove(op);
    (gates[op] ??= Completer<void>()).complete();
    gates.remove(op);
  }

  @override
  Future<UploadState?> load(String itemKey) async {
    await _enter('load');
    return super.load(itemKey);
  }

  @override
  Future<void> save(String itemKey, UploadState state) async {
    await _enter(state.uploadPath == null ? 'save-key' : 'save-path');
    return super.save(itemKey, state);
  }

  @override
  Future<void> clear(String itemKey) async {
    await _enter('clear');
    return super.clear(itemKey);
  }
}

void main() {
  late FakeUploadServer server;
  late _Store store;
  late BytesSource source;
  var keys = 0;

  // Every wait is tiny, so a held operation ends at its deadline; the waits that a passing
  // path takes are far below them.
  final tiny = UploadTimeouts(
    probe: Duration(milliseconds: 30),
    store: Duration(milliseconds: 30),
  );

  ResumableUploader uploader({
    UploadTimeouts? timeouts,
    Future<UploadSession> Function()? session,
  }) => ResumableUploader(
    client: StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: AbortAwareClient(server.client),
    ),
    store: store,
    chunkBytes: 10,
    newIdempotencyKey: () => 'key-${++keys}',
    timeouts: timeouts ?? tiny,
    session: session,
  );

  Future<UploadResult> run({
    UploadTimeouts? timeouts,
    Future<void>? cancel,
    Future<UploadSession> Function()? session,
  }) => uploader(timeouts: timeouts, session: session).upload(
    itemKey: 'item',
    blake3: _hash,
    size: 10,
    source: source,
    cancel: cancel,
  );

  setUp(() {
    server = FakeUploadServer();
    store = _Store();
    source = BytesSource(_bytes);
    keys = 0;
  });

  group('the session probe', () {
    setUp(() {
      server.intercept = (r) => _check(r)
          ? http.StreamedResponse(
              Stream.value(
                '{"type":"urn:stube:problem:unauthenticated","title":"t","status":401}'
                    .codeUnits,
              ),
              401,
              headers: {'content-type': 'application/problem+json'},
            )
          : null;
    });

    test('a_probe_that_hangs_times_out_as_session_unavailable', () async {
      await store.save('item', _saved());
      var probes = 0;

      final result = await run(
        session: () {
          probes++;
          return Completer<UploadSession>().future;
        },
      );

      expect(
        (result as UploadFailure).kind,
        UploadFailureKind.sessionUnavailable,
      );
      expect(result.retryable, isTrue);
      expect(probes, 1);
      expect(await store.load('item'), isNotNull, reason: 'the state is kept');
    });

    test('cancellation_stops_waiting_for_the_probe', () async {
      await store.save('item', _saved());
      final cancel = Completer<void>();

      // The probe's own deadline is the default 10 s, which this test never reaches.
      final result = await run(
        timeouts: UploadTimeouts(),
        cancel: cancel.future,
        session: () {
          cancel.complete();
          return Completer<UploadSession>().future;
        },
      );

      expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
      expect(await store.load('item'), isNotNull);
    });
  });

  group('the store', () {
    test('a_load_that_hangs_is_state_unavailable_before_any_request', () async {
      store.held.add('load');

      final result = await run();

      expect(
        (result as UploadFailure).kind,
        UploadFailureKind.stateUnavailable,
      );
      expect(result.retryable, isTrue);
      expect(server.seen, isEmpty);
    });

    test('a_save_of_the_key_that_hangs_sends_no_creation', () async {
      store.held.add('save-key');

      final result = await run();

      expect(
        (result as UploadFailure).kind,
        UploadFailureKind.stateUnavailable,
      );
      expect(server.seen.where(_creation), isEmpty);
      expect(server.seen.where((r) => !_check(r)), isEmpty);
    });

    test('a_save_of_the_path_that_hangs_sends_no_append', () async {
      store.held.add('save-path');

      final result = await run();

      expect(
        (result as UploadFailure).kind,
        UploadFailureKind.stateUnavailable,
      );
      expect(server.seen.where(_creation), hasLength(1));
      expect(server.requests('PATCH'), isEmpty);
      expect(server.requests('HEAD'), isEmpty);
    });

    test('a_clear_that_hangs_after_completion_still_completes', () async {
      store.held.add('clear');

      final result = await run();

      expect(result, isA<UploadCompleted>());
      expect(result.stateCleanupFailed, isTrue);
      expect(server.stored(uploadId(1)), _bytes);
    });

    test('cancel_during_a_load_is_cancelled_and_keeps_the_state', () async {
      await store.save('item', _saved());
      final cancel = Completer<void>();
      store.held.add('load');
      store.onEnter['load'] = cancel.complete;

      final result = await run(
        timeouts: UploadTimeouts(),
        cancel: cancel.future,
      );

      expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
      expect(server.seen, isEmpty);
      store
        ..onEnter.clear()
        ..release('load');
      expect(await store.load('item'), isNotNull);
    });

    test(
      'cancel_during_a_save_is_cancelled_with_no_request_it_guards',
      () async {
        final cancel = Completer<void>();
        store.held.add('save-key');
        store.onEnter['save-key'] = cancel.complete;

        final result = await run(
          timeouts: UploadTimeouts(),
          cancel: cancel.future,
        );

        expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
        expect(server.seen.where(_creation), isEmpty);
      },
    );

    test(
      'cancel_after_the_server_confirmed_completion_is_still_completed',
      () async {
        final cancel = Completer<void>();
        store.held.add('clear');
        store.onEnter['clear'] = cancel.complete;

        final result = await run(
          timeouts: UploadTimeouts(),
          cancel: cancel.future,
        );

        expect(result, isA<UploadCompleted>());
        expect(
          result.stateCleanupFailed,
          isTrue,
          reason: 'the clear was not finished',
        );
      },
    );
  });

  group('cancelling a request in flight', () {
    for (final (name, path, hit) in <(String, String?, bool Function(Seen))>[
      ('the_check', null, _check),
      ('the_creation', null, _creation),
      ('the_head', _route(1), (r) => r.method == 'HEAD'),
    ]) {
      test(
        'cancel_during_${name}_is_cancelled_and_nothing_more_is_sent',
        () async {
          if (path != null) await store.save('item', _saved(path));
          final cancel = Completer<void>();
          server.intercept = (r) {
            if (!hit(r)) return null;
            cancel.complete();
            return _hang();
          };

          final result = await run(
            timeouts: UploadTimeouts(),
            cancel: cancel.future,
          );

          final sent = server.seen.length;
          expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
          await Future<void>.delayed(Duration.zero);
          expect(server.seen, hasLength(sent));
          expect(server.requests('PATCH'), isEmpty);
        },
      );
    }
  });

  group('a write that was given up on', () {
    test('a_save_that_lands_late_is_awaited_by_the_next_call_and_no_unsaved_key_is_sent', () async {
      store.held.add('save-key');

      final first = await run();
      expect((first as UploadFailure).kind, UploadFailureKind.stateUnavailable);
      expect(store.entered.where((o) => o == 'save-key').length, 1);
      // The save is still pending: the next call sends nothing, not even a check.
      final before = server.seen.length;

      final second = await run();

      expect(
        (second as UploadFailure).kind,
        UploadFailureKind.stateUnavailable,
      );
      expect(server.seen, hasLength(before));
      expect(server.seen.where(_creation), isEmpty);

      // The save lands; the next call finds it as ordinary saved state and sends under it.
      store.release('save-key');
      await Future<void>.delayed(Duration.zero);
      final third = await run(timeouts: UploadTimeouts());

      expect(third, isA<UploadCompleted>());
      final creations = server.seen.where(_creation).toList();
      expect(creations, hasLength(1));
      expect(creations.single.headers['idempotency-key'], 'key-1');
      expect(
        keys,
        1,
        reason: 'no second key was made: the late save was the saved state',
      );
    });

    test('a_clear_that_lands_late_cannot_erase_the_next_calls_state', () async {
      store.held.add('clear');
      final first = await run();
      expect(first, isA<UploadCompleted>());
      expect(first.stateCleanupFailed, isTrue);

      final second = await run();
      expect(
        (second as UploadFailure).kind,
        UploadFailureKind.stateUnavailable,
      );

      store.release('clear');
      await Future<void>.delayed(Duration.zero);
      expect(
        await store.load('item'),
        isNull,
        reason: 'the clear landed before any new write',
      );
      final third = await run(timeouts: UploadTimeouts());
      expect(third, isA<UploadCompleted>());
      expect(keys, 2, reason: 'the new call made its own key and kept it');
    });

    test(
      'abandoned_writes_are_seen_by_another_uploader_over_the_same_store',
      () async {
        store.held.add('save-key');
        await run();
        final before = server.seen.length;

        final other = await uploader().upload(
          itemKey: 'item',
          blake3: _hash,
          size: 10,
          source: source,
        );

        expect(
          (other as UploadFailure).kind,
          UploadFailureKind.stateUnavailable,
        );
        expect(
          server.seen,
          hasLength(before),
          reason: 'not even a check is sent',
        );
        expect(server.seen.where(_creation), isEmpty);
      },
    );
  });
}
