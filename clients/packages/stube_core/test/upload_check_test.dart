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

/// Holds the token `old` until a refresh makes it `new`.
class _Auth implements AuthHandler {
  var _token = 'old';

  @override
  String? get accessToken => _token;

  @override
  Future<String?> refresh() async => _token = 'new';

  @override
  Future<void> startStepUp() async {}

  @override
  Future<void> signOut() async {}
}

http.StreamedResponse _unauthenticated() => http.StreamedResponse(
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
  }) =>
      ResumableUploader(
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

  group('a 401 for the check', () {
    test('is_retried_once_with_the_refreshed_token', () async {
      server.intercept = (r) =>
          _check(r) && r.headers['authorization'] == 'Bearer old'
          ? _unauthenticated()
          : null;
      final auth = _Auth();

      final result = await run(AbortAwareClient(server.client), auth: auth);

      expect(result, isA<UploadCompleted>());
      final checks = server.seen.where(_check).toList();
      expect(checks.map((r) => r.headers['authorization']), [
        'Bearer old',
        'Bearer new',
      ]);
    });

    test(
      'a_second_401_goes_to_the_session_probe_after_two_checks_at_most',
      () async {
        server.intercept = (r) => _check(r) ? _unauthenticated() : null;
        var probes = 0;

        final result = await run(
          AbortAwareClient(server.client),
          auth: _Auth(),
          session: () async {
            probes++;
            return UploadSession.alive;
          },
        );

        expect((result as UploadFailure).kind, UploadFailureKind.authRetry);
        expect(server.seen.where(_check), hasLength(2));
        expect(probes, 1);
        expect(server.seen, hasLength(2), reason: 'nothing else was sent');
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
