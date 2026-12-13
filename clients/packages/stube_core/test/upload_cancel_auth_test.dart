import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/fake_upload_server.dart';
import 'support/held_store.dart';
import 'support/manual_timers.dart';

final _hash = 'ab' * 32;

/// What the real `StubeClient` does with the auth handler is counted, not prevented: the
/// uploader cannot stop a refresh, a step-up or a sign-out that `send` starts.
class _Auth implements AuthHandler {
  _Auth({this.fresh = 'fresh', this.signOutError});

  final String? fresh;
  final Object? signOutError;
  var refreshes = 0;
  var stepUps = 0;
  var signOuts = 0;

  @override
  String? get accessToken => 'tok';

  @override
  Future<String?> refresh() async {
    refreshes++;
    return fresh;
  }

  @override
  Future<void> startStepUp() async => stepUps++;

  @override
  Future<void> signOut() async {
    signOuts++;
    final error = signOutError;
    if (error != null) throw error;
  }
}

http.StreamedResponse _problem(int status, String type) =>
    http.StreamedResponse(
      Stream.value(
        utf8.encode(jsonEncode({'type': type, 'title': 't', 'status': status})),
      ),
      status,
      headers: {'content-type': 'application/problem+json'},
    );

http.StreamedResponse _unauthenticated() =>
    _problem(401, 'urn:stube:problem:unauthenticated');

bool _check(Seen r) => r.path == '/api/v1/blobs/check';
bool _creation(Seen r) => r.method == 'POST' && r.path.endsWith('/uploads');

/// A refused token in the grace, on a request that `send` goes on with or gives up on.
class _Case {
  _Case(
    this.name,
    this.hold,
    this.auth, {
    this.first = _unauthenticated,
    this.later,
    this.refreshes = 0,
    this.stepUps = 0,
    this.signOuts = 0,
    this.sends = 0,
  });

  final String name;
  final bool Function(Seen) hold;
  final _Auth Function() auth;

  /// The answer the held request gets.
  final http.StreamedResponse Function() first;

  /// What the same request gets when `send` sends it again.
  final http.StreamedResponse Function()? later;

  /// What `StubeClient` does with the handler when the answer comes inside the grace.
  final int refreshes;
  final int stepUps;
  final int signOuts;

  /// The requests `send` makes by itself while it handles the answer.
  final int sends;
}

void main() {
  late FakeUploadServer server;
  late HeldStore store;
  late ManualTimers timers;
  late Completer<void> cancel;
  late _Auth auth;
  var probes = 0;

  const grace = Duration(seconds: 5);
  final bounded = UploadTimeouts(
    request: Duration(seconds: 10),
    chunkBase: Duration(seconds: 10),
    abortGrace: Duration(seconds: 5),
  );

  Future<UploadResult> start() =>
      ResumableUploader(
        client: StubeClient(
          baseUrl: Uri.parse('https://home.example.org'),
          auth: auth,
          httpClient: server.client,
        ),
        store: store,
        chunkBytes: 10,
        newIdempotencyKey: () => 'key',
        timeouts: bounded,
        timers: timers.call,
        session: () async {
          probes++;
          return UploadSession.alive;
        },
      ).upload(
        itemKey: 'item',
        blake3: _hash,
        size: 10,
        source: BytesSource(List.generate(10, (i) => i + 1)),
        cancel: cancel.future,
      );

  setUp(() {
    server = FakeUploadServer();
    store = HeldStore();
    timers = ManualTimers();
    cancel = Completer<void>();
    probes = 0;
  });

  final cases = [
    // The presence check carries a body, so `send` refreshes and then gives up.
    _Case(
      'a_refreshed_token_on_a_request_with_a_body',
      _check,
      _Auth.new,
      refreshes: 1,
    ),
    _Case(
      'a_refresh_that_gives_no_token',
      _check,
      () => _Auth(fresh: null),
      refreshes: 1,
    ),
    // The creation has no body, so `send` repeats it with the fresh token, is refused
    // again and signs out.
    for (final (name, error) in <(String, Object)>[
      (
        'a_second_refusal_whose_sign_out_is_blocked',
        const SignOutBlocked(SignOutBlock.accountLocked),
      ),
      (
        'a_second_refusal_whose_sign_out_failed_after_the_revocation',
        const SignOutSecretFailure(revoked: true),
      ),
      (
        'a_second_refusal_whose_sign_out_failed_before_the_revocation',
        const SignOutSecretFailure(revoked: false),
      ),
      ('a_second_refusal_after_a_completed_sign_out', 0),
    ])
      _Case(
        name,
        _creation,
        () => _Auth(signOutError: error is int ? null : error),
        later: _unauthenticated,
        refreshes: 1,
        signOuts: 1,
        sends: 1,
      ),
    _Case(
      'a_step_up_required_answer',
      _creation,
      _Auth.new,
      first: () => _problem(401, 'urn:stube:problem:step-up-required'),
      stepUps: 1,
    ),
  ];

  for (final c in cases) {
    group(c.name, () {
      Future<(Future<UploadResult>, Completer<http.StreamedResponse?>)>
      begin() async {
        auth = c.auth();
        final held = Completer<http.StreamedResponse?>();
        var taken = false;
        server.intercept = (r) {
          if (!c.hold(r)) return null;
          if (taken) return c.later?.call();
          taken = true;
          return held.future;
        };
        final done = start();
        await pumpEventQueue();
        expect(taken, isTrue, reason: 'the request is in flight');
        return (done, held);
      }

      test(
        'is_cancelled_without_asking_the_session_when_it_comes_in_the_grace',
        () async {
          final (done, held) = await begin();
          final writes = store.entered.length;
          final requests = server.seen.length;

          cancel.complete();
          await pumpEventQueue();
          held.complete(c.first());
          final result = await done;
          await timers.advance(bounded.request + grace);

          expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
          expect(probes, 0, reason: 'the session is not asked after a cancel');
          expect(
            (auth.refreshes, auth.stepUps, auth.signOuts),
            (c.refreshes, c.stepUps, c.signOuts),
            reason: 'what StubeClient does with the handler, unchanged',
          );
          expect(
            server.seen,
            hasLength(requests + c.sends),
            reason:
                'only what StubeClient sends itself, none from the uploader',
          );
          expect(
            store.entered.skip(writes),
            isEmpty,
            reason: 'no store step after the cancel',
          );
          expect(result.stateCleanupFailed, isFalse);
        },
      );

      test('is_cancelled_without_asking_the_session_when_it_comes_after_the_grace', () async {
        final (done, held) = await begin();

        cancel.complete();
        await timers.advance(grace);
        final result = await done;
        final writes = store.entered.length;
        final requests = server.seen.length;
        expect(
          (auth.refreshes, auth.stepUps, auth.signOuts),
          (0, 0, 0),
          reason: 'nothing has answered yet',
        );
        held.complete(c.first());
        await pumpEventQueue();
        await timers.advance(bounded.request + grace);

        expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
        expect(probes, 0);
        // The call is over, but StubeClient is still inside `send` and handles the late
        // answer as it always does: the handler is called, the uploader is not.
        expect(
          (auth.refreshes, auth.stepUps, auth.signOuts),
          (c.refreshes, c.stepUps, c.signOuts),
          reason: 'what StubeClient does with a late answer, unchanged',
        );
        expect(
          server.seen,
          hasLength(requests + c.sends),
          reason: 'only what StubeClient sends itself',
        );
        expect(store.entered, hasLength(writes), reason: 'no store step');
        expect(timers.active, 0);
      });
    });
  }

  group('a failure that is not about the token', () {
    final throwers = <String, Object Function()>{
      'a_state_error': () => StateError('boom SECRET'),
      'a_plain_exception': () => Exception('boom SECRET'),
      'a_format_exception': () => const FormatException('boom SECRET'),
    };
    for (final MapEntry(key: name, value: make) in throwers.entries) {
      for (final inGrace in [true, false]) {
        test(
          '${name}_thrown_${inGrace ? 'in' : 'after'}_the_grace_is_cancelled',
          () async {
            auth = _Auth();
            final held = Completer<http.StreamedResponse?>();
            server.intercept = (r) => _creation(r) ? held.future : null;
            final done = start();
            await pumpEventQueue();
            final writes = store.entered.length;
            final requests = server.seen.length;

            cancel.complete();
            if (inGrace) {
              await pumpEventQueue();
              held.completeError(make());
            } else {
              await timers.advance(grace);
            }
            final result = await done;
            if (!inGrace) {
              held.completeError(make());
              await pumpEventQueue();
            }
            await timers.advance(bounded.request + grace);

            expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
            expect('$result', isNot(contains('SECRET')));
            expect(probes, 0);
            expect(store.entered, hasLength(writes), reason: 'no store step');
            expect(server.seen, hasLength(requests), reason: 'no request');
            expect((auth.refreshes, auth.stepUps, auth.signOuts), (0, 0, 0));
          },
        );
      }
    }
  });

  test(
    'a_returned_401_with_a_static_token_is_cancelled_in_the_grace',
    () async {
      final held = Completer<http.StreamedResponse?>();
      server.intercept = (r) => _creation(r) ? held.future : null;
      final done =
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
            session: () async {
              probes++;
              return UploadSession.alive;
            },
          ).upload(
            itemKey: 'item',
            blake3: _hash,
            size: 10,
            source: BytesSource(List.generate(10, (i) => i + 1)),
            cancel: cancel.future,
          );
      await pumpEventQueue();

      cancel.complete();
      await pumpEventQueue();
      held.complete(_unauthenticated());
      final result = await done;

      expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
      expect(probes, 0);
    },
  );
}
