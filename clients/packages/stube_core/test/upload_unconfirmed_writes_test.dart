import 'dart:async';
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

bool _check(Seen r) => r.path == '/api/v1/blobs/check';

bool _creation(Seen r) => r.method == 'POST' && r.path.endsWith('/uploads');

Future<http.StreamedResponse> _hang() =>
    Completer<http.StreamedResponse>().future;

String _route(int n) => '/api/v1/uploads/${uploadId(n)}';

/// State for an upload the server may have forgotten.
UploadState _saved({required String path}) =>
    UploadState(blake3: _hash, size: 10, idempotencyKey: 'k', uploadPath: path);

/// State for other content: the call has to clear it.
UploadState get _unusable =>
    UploadState(blake3: 'cd' * 32, size: 10, idempotencyKey: 'old');

void main() {
  late FakeUploadServer server;
  late HeldStore store;
  late BytesSource source;
  late List<String> log;
  var keys = 0;

  final tiny = UploadTimeouts(store: Duration(milliseconds: 30));
  final patient = UploadTimeouts();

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

  Future<UploadResult> run({
    ResumableUploader? by,
    Future<void>? cancel,
    UploadTimeouts? timeouts,
  }) => (by ?? uploader(timeouts)).upload(
    itemKey: 'item',
    blake3: _hash,
    size: 10,
    source: source,
    cancel: cancel,
  );

  Iterable<String> storeOps() => store.entered;

  setUp(() {
    server = FakeUploadServer();
    store = HeldStore();
    source = BytesSource(_bytes);
    keys = 0;
    log = [];
    for (final op in ['load', 'save-key', 'save-path', 'clear']) {
      store.onEnter[op] = () => log.add('store:$op');
    }
  });

  test(
    'a_clear_of_unusable_state_that_hangs_ends_the_call_before_any_write',
    () async {
      await store.save('item', _unusable);
      store.entered.clear();
      store.held.add('clear');

      final result = await run();

      expect(
        (result as UploadFailure).kind,
        UploadFailureKind.stateUnavailable,
      );
      expect(result.retryable, isTrue);
      expect(result.stateCleanupFailed, isTrue);
      expect(storeOps(), [
        'load',
        'clear',
      ], reason: 'no save follows the clear');
      expect(server.seen.where((r) => !_check(r)), isEmpty);

      // The clear lands afterwards: it changes nothing in the call that has returned.
      store.release('clear');
      await pumpEventQueue();
      expect(storeOps(), ['load', 'clear']);
      expect(await store.load('item'), isNull);
      expect(server.seen.where((r) => !_check(r)), isEmpty);
    },
  );

  test(
    'a_clear_of_unusable_state_that_throws_ends_the_call_the_same_way',
    () async {
      await store.save('item', _unusable);
      store.entered.clear();
      store.failing.add('clear');

      final result = await run();

      expect(
        (result as UploadFailure).kind,
        UploadFailureKind.stateUnavailable,
      );
      expect(result.stateCleanupFailed, isTrue);
      expect(storeOps(), ['load', 'clear']);
      expect(server.seen.where((r) => !_check(r)), isEmpty);
    },
  );

  group('a cancel then the delayed write is released', () {
    test('during_a_save_leaves_the_store_as_that_write_leaves_it', () async {
      final cancel = Completer<void>();
      store
        ..held.add('save-key')
        ..onEnter['save-key'] = cancel.complete;

      final result = await run(timeouts: patient, cancel: cancel.future);

      expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
      store.release('save-key');
      await pumpEventQueue();
      expect(storeOps().where((o) => o.startsWith('save')), ['save-key']);
      expect((await store.load('item'))!.idempotencyKey, 'key-1');
      expect(server.seen.where(_creation), isEmpty);
    });

    test('during_a_clear_starts_no_save_and_the_clear_lands_alone', () async {
      await store.save('item', _unusable);
      store.entered.clear();
      final cancel = Completer<void>();
      store
        ..held.add('clear')
        ..onEnter['clear'] = cancel.complete;

      final result = await run(timeouts: patient, cancel: cancel.future);

      expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
      expect(result.stateCleanupFailed, isTrue);
      store.release('clear');
      await pumpEventQueue();
      expect(storeOps(), ['load', 'clear'], reason: 'no save after the cancel');
      expect(await store.load('item'), isNull);
    });

    test('during_the_clear_of_a_gone_upload_is_followed_by_no_save', () async {
      await store.save('item', _saved(path: _route(1)));
      server.forget(uploadId(1));
      store.entered.clear();
      final cancel = Completer<void>();
      store
        ..held.add('clear')
        ..onEnter['clear'] = cancel.complete;

      final result = await run(timeouts: patient, cancel: cancel.future);

      expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
      expect(result.stateCleanupFailed, isTrue);
      store.release('clear');
      await pumpEventQueue();
      expect(storeOps(), ['load', 'clear'], reason: 'no save after the cancel');
      expect(server.seen.where(_creation), isEmpty);
    });

    test(
      'just_after_the_clear_of_a_gone_upload_is_followed_by_no_save',
      () async {
        await store.save('item', _saved(path: _route(1)));
        server.forget(uploadId(1));
        store.entered.clear();
        final cancel = Completer<void>();
        store.onDone['clear'] = cancel.complete;

        final result = await run(timeouts: patient, cancel: cancel.future);

        expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
        expect(storeOps(), ['load', 'clear']);
        expect(server.seen.where(_creation), isEmpty);
      },
    );
  });

  test(
    'a_cancel_while_settling_an_abandoned_write_is_cancelled_and_does_nothing',
    () async {
      store.held.add('save-key');
      final first = await run();
      expect((first as UploadFailure).kind, UploadFailureKind.stateUnavailable);
      final seen = server.seen.length;
      final ops = storeOps().length;

      final cancel = Completer<void>();
      final second = run(timeouts: patient, cancel: cancel.future);
      await pumpEventQueue();
      cancel.complete();
      final result = await second;

      expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
      expect(server.seen, hasLength(seen));
      expect(storeOps(), hasLength(ops), reason: 'no load, no write');
    },
  );

  test('a_cancel_seen_before_a_save_would_start_attempts_no_save', () async {
    final cancel = Completer<void>();
    server.intercept = (r) {
      if (_check(r)) cancel.complete();
      return null;
    };

    final result = await run(timeouts: patient, cancel: cancel.future);

    expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
    expect(storeOps().where((o) => o.startsWith('save')), isEmpty);
    expect(server.seen.where(_creation), isEmpty);
  });

  test(
    'another_uploader_settles_a_late_save_then_sends_under_that_key',
    () async {
      store.held.add('save-key');
      final first = await run();
      expect((first as UploadFailure).kind, UploadFailureKind.stateUnavailable);
      server.intercept = (r) {
        log.add('http:${r.method} ${r.path.split('/').last}');
        return null;
      };
      log.add('first call returned');

      final second = run(by: uploader(patient));
      await pumpEventQueue();
      expect(log, [
        'store:load',
        'store:save-key',
        'first call returned',
      ], reason: 'the second call is waiting: no store or network step yet');

      log.add('release');
      store.release('save-key');
      final result = await second;

      expect(result, isA<UploadCompleted>());
      expect(log.sublist(log.indexOf('release')).take(4), [
        'release',
        'store:load',
        'http:POST check',
        'http:POST uploads',
      ], reason: 'the second call loaded after the late save landed');
      expect(keys, 1, reason: 'no fresh key: the late save is the saved state');
      expect(
        server.seen.where(_creation).single.headers['idempotency-key'],
        'key-1',
      );
    },
  );

  test(
    'a_late_clear_lands_before_the_next_call_loads_and_its_state_survives',
    () async {
      store.held.add('clear');
      final first = await run();
      expect(first.stateCleanupFailed, isTrue);
      final cancel = Completer<void>();
      server.intercept = (r) {
        log.add('http:${r.method}');
        if (r.method != 'PATCH') return null;
        cancel.complete();
        return _hang();
      };
      log.add('first call returned');

      final second = run(by: uploader(patient), cancel: cancel.future);
      await pumpEventQueue();
      expect(log.last, 'first call returned', reason: 'the second call waits');
      log.add('release');
      store.release('clear');
      final result = await second;

      expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
      final from = log.indexOf('release');
      expect(log.sublist(from).take(2), ['release', 'store:load']);
      final state = await store.load('item');
      expect(
        state,
        isNotNull,
        reason: 'the late clear did not erase the next call state',
      );
      expect(state!.idempotencyKey, 'key-2');
      expect(state.uploadPath, isNotNull);
    },
  );
}
