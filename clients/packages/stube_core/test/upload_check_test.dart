import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/abort_aware_client.dart';
import 'support/fake_upload_server.dart';

final _hash = 'ab' * 32;

bool _check(Seen r) => r.path == '/api/v1/blobs/check';

bool _creation(Seen r) => r.method == 'POST' && r.path.endsWith('/uploads');

/// A store that counts the writes made once the call has returned.
class _WatchedStore extends InMemoryUploadStateStore {
  var returned = false;
  var writesAfterReturn = 0;

  @override
  Future<void> save(String itemKey, UploadState state) {
    if (returned) writesAfterReturn++;
    return super.save(itemKey, state);
  }

  @override
  Future<void> clear(String itemKey) {
    if (returned) writesAfterReturn++;
    return super.clear(itemKey);
  }
}

/// Holds the token `old` until a refresh makes it `fresh` (or fails when it is null).
class _Auth implements AuthHandler {
  _Auth({this.fresh = 'new'});

  final String? fresh;
  var _token = 'old';
  var refreshes = 0;
  var signOuts = 0;
  var stepUps = 0;

  @override
  String? get accessToken => _token;

  @override
  Future<String?> refresh() async {
    refreshes++;
    final next = fresh;
    if (next != null) _token = next;
    return next;
  }

  @override
  Future<void> startStepUp() async => stepUps++;

  @override
  Future<void> signOut() async => signOuts++;
}

http.StreamedResponse _problem(String type) => http.StreamedResponse(
  Stream.value(
    utf8.encode(jsonEncode({'type': type, 'title': 't', 'status': 401})),
  ),
  401,
  headers: {'content-type': 'application/problem+json'},
);

http.StreamedResponse _unauthenticated() =>
    _problem('urn:stube:problem:unauthenticated');

void main() {
  late FakeUploadServer server;
  late _WatchedStore store;
  final source = BytesSource(List.filled(4, 1));

  Future<UploadResult> run(
    http.Client http, {
    UploadTimeouts? timeouts,
    Future<void>? cancel,
    AuthHandler? auth,
    Uri? base,
    Future<UploadSession> Function()? session,
  }) {
    addTearDown(http.close);
    return ResumableUploader(
      client: StubeClient(
        baseUrl: base ?? Uri.parse('https://home.example.org'),
        bearerToken: auth == null ? () => 'tok' : null,
        auth: auth,
        httpClient: http,
      ),
      store: store,
      chunkBytes: 4,
      newIdempotencyKey: () => 'key',
      timeouts: timeouts,
      session: session,
    ).upload(
      itemKey: 'item',
      blake3: _hash,
      size: 4,
      source: source,
      cancel: cancel,
    );
  }

  setUp(() {
    server = FakeUploadServer();
    store = _WatchedStore();
  });

  test(
    'the_check_carries_the_bearer_and_a_json_body_and_no_idempotency_key',
    () async {
      final result = await run(AbortAwareClient(server.client));

      expect(result, isA<UploadCompleted>());
      final check = server.seen.firstWhere(_check);
      expect(check.method, 'POST');
      expect(check.headers['authorization'], 'Bearer tok');
      expect(check.headers['content-type'], startsWith('application/json'));
      expect(check.headers, isNot(contains('idempotency-key')));
      expect(jsonDecode(utf8.decode(check.body)), {
        'hashes': [_hash],
      });
    },
  );

  test('a_malformed_check_answer_is_a_contract_violation', () async {
    server.intercept = (r) => _check(r)
        ? http.StreamedResponse(
            Stream.value(utf8.encode('{"present": 3}')),
            200,
            headers: {'content-type': 'application/json'},
          )
        : null;

    final result = await run(AbortAwareClient(server.client));

    expect((result as UploadFailure).kind, UploadFailureKind.contractViolation);
    expect(server.seen, hasLength(1));
  });

  group('a refused token for the check', () {
    // Every case: the check is sent once and nothing else is sent after it.
    Future<
      ({UploadResult result, int checks, int sent, int probes, _Auth? auth})
    >
    refused({
      required _Auth? auth,
      UploadSession probe = UploadSession.alive,
      String type = 'urn:stube:problem:unauthenticated',
    }) async {
      server = FakeUploadServer()
        ..intercept = (r) => _check(r) ? _problem(type) : null;
      var probes = 0;
      final result = await run(
        AbortAwareClient(server.client),
        auth: auth,
        session: () async {
          probes++;
          return probe;
        },
      );
      return (
        result: result,
        checks: server.seen.where(_check).length,
        sent: server.seen.length,
        probes: probes,
        auth: auth,
      );
    }

    test(
      'after_a_refresh_is_not_sent_again_and_the_probe_says_what_is_left',
      () async {
        final expected = {
          UploadSession.alive: UploadFailureKind.authRetry,
          UploadSession.signedOut: UploadFailureKind.signInRequired,
          UploadSession.indeterminate: UploadFailureKind.sessionUnavailable,
        };
        for (final MapEntry(key: probe, value: kind) in expected.entries) {
          final auth = _Auth();
          final seen = await refused(auth: auth, probe: probe);

          expect((seen.result as UploadFailure).kind, kind, reason: '$probe');
          expect(seen.checks, 1);
          expect(seen.sent, 1, reason: 'no upload request');
          expect(auth.refreshes, 1);
          expect(auth.signOuts, 0);
          expect(seen.probes, 1);
          expect(await store.load('item'), isNull);
        }
      },
    );

    test('when_the_refresh_gives_nothing_is_not_sent_again_either', () async {
      final auth = _Auth(fresh: null);

      final seen = await refused(auth: auth);

      expect((seen.result as UploadFailure).kind, UploadFailureKind.authRetry);
      expect((seen.checks, seen.sent, seen.probes), (1, 1, 1));
      expect((auth.refreshes, auth.signOuts, auth.stepUps), (1, 0, 0));
    });

    test('with_a_static_bearer_is_not_sent_again', () async {
      final seen = await refused(auth: null);

      expect((seen.result as UploadFailure).kind, UploadFailureKind.authRetry);
      expect((seen.checks, seen.sent, seen.probes), (1, 1, 1));
    });

    test('a_step_up_starts_it_once_and_asks_no_probe', () async {
      final auth = _Auth();

      final seen = await refused(
        auth: auth,
        type: 'urn:stube:problem:step-up-required',
      );

      expect((seen.result as UploadFailure).kind, UploadFailureKind.authRetry);
      expect((seen.checks, seen.sent, seen.probes), (1, 1, 0));
      expect((auth.stepUps, auth.refreshes, auth.signOuts), (1, 0, 0));
    });

    test(
      'a_body_less_creation_refused_twice_refreshes_once_and_signs_out_once',
      () async {
        server.intercept = (r) => _creation(r) ? _unauthenticated() : null;
        final auth = _Auth();

        final result = await run(
          AbortAwareClient(server.client),
          auth: auth,
          session: () async => UploadSession.signedOut,
        );

        expect(
          (result as UploadFailure).kind,
          UploadFailureKind.signInRequired,
        );
        expect(server.seen.where(_creation), hasLength(2));
        expect(server.seen.where(_check), hasLength(1));
        expect((auth.refreshes, auth.signOuts), (1, 1));
      },
    );
  });

  group('over a real socket', () {
    late HttpServer http1;
    late Uri base;
    var requests = 0;
    var closed = 0;
    final sockets = <Socket>[];

    setUp(() async {
      requests = 0;
      closed = 0;
      http1 = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      base = Uri.parse('http://127.0.0.1:${http1.port}');
      http1.listen((request) async {
        requests++;
        // The check is never answered; the socket closing is the only thing that ends it.
        final socket = await request.response.detachSocket(writeHeaders: false);
        sockets.add(socket);
        socket.listen(
          (_) {},
          onDone: () => closed++,
          onError: (Object _) => closed++,
        );
      });
    });

    tearDown(() async {
      for (final socket in sockets) {
        socket.destroy();
      }
      await http1.close(force: true);
    });

    Future<void> settle() =>
        Future<void>.delayed(const Duration(milliseconds: 100));

    test('a_caller_cancel_closes_the_check_connection_at_once', () async {
      final cancel = Completer<void>();
      Timer(const Duration(milliseconds: 50), cancel.complete);
      final watch = Stopwatch()..start();

      final result = await run(
        uploadHttpClient(),
        base: base,
        cancel: cancel.future,
        timeouts: UploadTimeouts(request: Duration(seconds: 30)),
      );
      store.returned = true;
      await settle();

      expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
      expect(watch.elapsedMilliseconds, lessThan(1000));
      expect(requests, 1);
      expect(closed, 1, reason: 'the server saw the connection close');
      expect(store.writesAfterReturn, 0);
    });

    test('a_deadline_closes_the_check_connection_and_times_out', () async {
      final result = await run(
        uploadHttpClient(),
        base: base,
        timeouts: UploadTimeouts(
          request: Duration(milliseconds: 50),
          abortGrace: Duration(seconds: 30),
        ),
      );
      store.returned = true;
      await settle();

      expect((result as UploadFailure).kind, UploadFailureKind.timedOut);
      expect(requests, 1);
      expect(closed, 1);
      expect(store.writesAfterReturn, 0);
    });
  });

  test(
    'a_check_that_answers_after_the_call_returned_changes_nothing',
    () async {
      final late = Completer<http.StreamedResponse>();
      server.intercept = (r) => _check(r) ? late.future : null;

      final result = await run(
        AbortAwareClient(server.client),
        timeouts: UploadTimeouts(
          request: Duration(milliseconds: 20),
          abortGrace: Duration(milliseconds: 20),
        ),
      );
      store.returned = true;
      final before = server.seen.length;
      late.complete(
        http.StreamedResponse(
          Stream.value(
            utf8.encode(
              jsonEncode({
                'present': [
                  {'blake3': _hash, 'expires_at': '2030-01-02T03:04:05Z'},
                ],
                'absent': <String>[],
              }),
            ),
          ),
          200,
          headers: {'content-type': 'application/json'},
        ),
      );
      await Future<void>.delayed(const Duration(milliseconds: 60));

      expect((result as UploadFailure).kind, UploadFailureKind.timedOut);
      expect(store.writesAfterReturn, 0);
      expect(server.seen, hasLength(before));
      expect(await store.load('item'), isNull);
    },
  );
}
