import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/fake_upload_server.dart';

const _sentinel = 'SENTINEL-77aa';
final _hash = 'ab' * 32;
final _bytes = Uint8List.fromList(List.generate(10, (i) => i + 1));

class _Secrets implements SecretStore {
  final values = <String, String>{};
  bool failDelete = false;

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async {
    if (failDelete) throw StateError('keystore');
    values.remove(key);
  }
}

/// What the app does with a `TokenManager`: the real manager behind an `AuthHandler`.
class _Auth implements AuthHandler {
  _Auth(this.manager);

  final TokenManager manager;
  var stepUps = 0;
  var signOuts = 0;

  @override
  String? get accessToken => manager.accessToken ?? 'access-0';

  @override
  Future<String?> refresh() => manager.refresh();

  @override
  Future<void> startStepUp() async => stepUps++;

  @override
  Future<void> signOut() async {
    signOuts++;
    await manager.signOut();
  }
}

/// An `AuthHandler` whose refresh works and whose sign-out fails as the account's can.
class _SignOutFails implements AuthHandler {
  _SignOutFails(this.error);

  final Object error;

  @override
  String? get accessToken => 'access-0';

  @override
  Future<String?> refresh() async => 'access-1';

  @override
  Future<void> startStepUp() async {}

  @override
  Future<void> signOut() async => throw error;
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

void main() {
  late Directory temp;
  late FakeUploadServer server;
  late BytesSource source;
  late _Secrets secrets;
  late _Auth auth;
  late InMemoryUploadStateStore store;
  late List<http.Request> tokenRequests;
  late http.Response Function() tokenAnswer;
  var revoked = false;
  var probes = 0;

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('stube-session-test');
    server = FakeUploadServer();
    source = BytesSource(_bytes);
    secrets = _Secrets()..values['stube.refresh.account-1'] = 'refresh-0';
    store = InMemoryUploadStateStore();
    tokenRequests = [];
    revoked = false;
    probes = 0;
    tokenAnswer = () => http.Response('', 500);
    final manager = TokenManager(
      secrets: secrets,
      accountKey: 'account-1',
      tokenEndpoint: Uri.parse('https://home.example.org/oauth/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      onSignedOut: () => revoked = true,
      httpClient: MockClient((request) async {
        tokenRequests.add(request);
        return tokenAnswer();
      }),
    );
    auth = _Auth(manager);
  });

  tearDown(() => temp.delete(recursive: true));

  Future<UploadSession> probe() async {
    probes++;
    return uploadSessionFrom(await auth.manager.presence(), revoked: revoked);
  }

  Future<UploadResult> run({
    Future<UploadSession> Function()? session,
    bool useProbe = true,
  }) => ResumableUploader(
    client: StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      auth: auth,
      httpClient: server.client,
    ),
    store: store,
    chunkBytes: 4,
    newIdempotencyKey: () => 'key',
    session: useProbe ? (session ?? probe) : null,
  ).upload(itemKey: 'item', blake3: _hash, size: 10, source: source);

  void patchUnauthenticated() =>
      server.intercept = (r) => r.method == 'PATCH' ? _unauthenticated() : null;

  http.Response invalidGrant() =>
      http.Response('{"error":"invalid_grant"}', 400);

  group('uploadSessionFrom', () {
    test('upload_session_from_maps_presence_and_revocation', () {
      const expected = {
        TokenPresence.stored: UploadSession.alive,
        TokenPresence.absent: UploadSession.signedOut,
        TokenPresence.pendingAdopt: UploadSession.indeterminate,
        TokenPresence.locked: UploadSession.indeterminate,
        TokenPresence.lockUnavailable: UploadSession.indeterminate,
        TokenPresence.keystoreUnavailable: UploadSession.indeterminate,
      };
      for (final presence in TokenPresence.values) {
        expect(
          uploadSessionFrom(presence, revoked: false),
          expected[presence],
          reason: '$presence',
        );
        expect(
          uploadSessionFrom(presence, revoked: true),
          UploadSession.signedOut,
          reason: '$presence revoked',
        );
      }
      expect(expected.keys.toSet(), TokenPresence.values.toSet());
    });
  });

  group('a refused token', () {
    test('refresh_null_with_an_active_session_is_retryable', () async {
      patchUnauthenticated();

      final result = await run();

      expect((result as UploadFailure).kind, UploadFailureKind.authRetry);
      expect(result.retryable, isTrue);
      expect(server.requests('PATCH'), hasLength(1), reason: 'body sent once');
      expect(tokenRequests, hasLength(1));
      expect(probes, 1);
      expect((await store.load('item'))!.uploadPath, isNotNull);
    });

    test('refresh_null_after_revocation_requires_sign_in', () async {
      tokenAnswer = invalidGrant;
      patchUnauthenticated();

      final result = await run();

      expect((result as UploadFailure).kind, UploadFailureKind.signInRequired);
      expect(result.retryable, isFalse);
      expect(server.requests('PATCH'), hasLength(1));
      expect(probes, 1);
      expect(await store.load('item'), isNotNull, reason: 'state kept');
    });

    test('a_revoked_token_that_stays_stored_still_requires_sign_in', () async {
      tokenAnswer = invalidGrant;
      secrets.failDelete = true;
      patchUnauthenticated();

      final result = await run();

      expect(await auth.manager.presence(), TokenPresence.stored);
      expect((result as UploadFailure).kind, UploadFailureKind.signInRequired);
    });

    test('a_refreshed_token_does_not_replay_the_body', () async {
      tokenAnswer = () => http.Response(
        '{"access_token":"access-1","refresh_token":"refresh-1","expires_in":3600}',
        200,
      );
      patchUnauthenticated();

      final result = await run();

      expect((result as UploadFailure).kind, UploadFailureKind.authRetry);
      expect(server.requests('PATCH'), hasLength(1), reason: 'never replayed');
      expect(tokenRequests, hasLength(1));
      expect(probes, 1);
    });

    test(
      'a_second_401_after_a_refresh_signs_out_and_requires_sign_in',
      () async {
        tokenAnswer = () => http.Response(
          '{"access_token":"access-1","refresh_token":"refresh-1","expires_in":3600}',
          200,
        );
        server.intercept = (r) =>
            r.method == 'POST' && r.path.endsWith('/uploads')
            ? _unauthenticated()
            : null;

        final result = await run();

        expect(
          (result as UploadFailure).kind,
          UploadFailureKind.signInRequired,
        );
        expect(auth.signOuts, 1);
        expect(
          server.requests('POST').where((r) => r.path.endsWith('/uploads')),
          hasLength(2),
          reason: 'a body-less request replays once',
        );
        expect(probes, 1);
      },
    );

    test('an_indeterminate_session_is_retryable_not_signed_out', () async {
      patchUnauthenticated();

      final result = await run(
        session: () async => UploadSession.indeterminate,
      );

      expect(
        (result as UploadFailure).kind,
        UploadFailureKind.sessionUnavailable,
      );
      expect(result.retryable, isTrue);
    });

    test('a_probe_that_throws_or_rejects_is_session_unavailable', () async {
      for (final probe in <Future<UploadSession> Function()>[
        () => throw StateError(_sentinel),
        () => Future<UploadSession>.error(StateError(_sentinel)),
      ]) {
        server = FakeUploadServer();
        patchUnauthenticated();
        await store.clear('item');

        final result = await run(session: probe);

        expect(
          (result as UploadFailure).kind,
          UploadFailureKind.sessionUnavailable,
        );
        expect('$result', isNot(contains(_sentinel)));
      }
    });

    test('without_a_probe_a_refused_token_is_auth_retry', () async {
      tokenAnswer = invalidGrant;
      patchUnauthenticated();

      final result = await run(useProbe: false);

      expect((result as UploadFailure).kind, UploadFailureKind.authRetry);
      expect(probes, 0);
    });
  });

  group('failures that never ask the session', () {
    test('step_up_forbidden_and_server_errors_do_not_probe', () async {
      for (final (status, type, kind) in [
        (
          401,
          'urn:stube:problem:step-up-required',
          UploadFailureKind.authRetry,
        ),
        (403, 'urn:stube:problem:forbidden', UploadFailureKind.forbidden),
        (500, 'urn:stube:problem:internal', UploadFailureKind.server),
      ]) {
        server = FakeUploadServer();
        server.intercept = (r) =>
            r.method == 'PATCH' ? _problem(status, type) : null;
        await store.clear('item');

        final result = await run();

        expect((result as UploadFailure).kind, kind, reason: type);
        expect(probes, 0, reason: type);
      }
      expect(auth.stepUps, 1);
    });
  });

  group('a sign-out that fails after a second 401', () {
    Future<UploadResult> runWith(
      AuthHandler handler, {
      Future<UploadSession> Function()? session,
    }) => ResumableUploader(
      client: StubeClient(
        baseUrl: Uri.parse('https://home.example.org'),
        auth: handler,
        httpClient: server.client,
      ),
      store: store,
      chunkBytes: 4,
      newIdempotencyKey: () => 'key',
      session: session,
    ).upload(itemKey: 'item', blake3: _hash, size: 10, source: source);

    bool creation(Seen r) => r.method == 'POST' && r.path.endsWith('/uploads');

    test(
      'a_sign_out_that_fails_is_decided_by_the_probe_or_the_revocation',
      () async {
        // The server answers 401 twice, so the client replays the body-less creation, then
        // signs out; a body is never replayed, so no PATCH is ever sent.
        for (final (error, revokedKnown) in <(Object, bool)>[
          (const SignOutBlocked(SignOutBlock.accountLocked), false),
          (const SignOutBlocked(SignOutBlock.lockUnavailable), false),
          (const SignOutSecretFailure(revoked: false), false),
          (const SignOutSecretFailure(revoked: true), true),
        ]) {
          for (final (session, kind) in <(UploadSession?, UploadFailureKind)>[
            (
              null,
              revokedKnown
                  ? UploadFailureKind.signInRequired
                  : UploadFailureKind.authRetry,
            ),
            (
              UploadSession.alive,
              revokedKnown
                  ? UploadFailureKind.signInRequired
                  : UploadFailureKind.authRetry,
            ),
            (
              UploadSession.indeterminate,
              revokedKnown
                  ? UploadFailureKind.signInRequired
                  : UploadFailureKind.sessionUnavailable,
            ),
            (
              UploadSession.signedOut,
              revokedKnown
                  ? UploadFailureKind.signInRequired
                  : UploadFailureKind.signInRequired,
            ),
          ]) {
            server = FakeUploadServer();
            server.intercept = (r) => creation(r) ? _unauthenticated() : null;
            await store.clear('item');
            var asked = 0;

            final result = await runWith(
              _SignOutFails(error),
              session: session == null
                  ? null
                  : () async {
                      asked++;
                      return session;
                    },
            );

            final why = '$error with $session';
            expect((result as UploadFailure).kind, kind, reason: why);
            expect(asked, session == null || revokedKnown ? 0 : 1, reason: why);
            expect(server.requests('PATCH'), isEmpty, reason: why);
            expect(server.seen.where(creation), hasLength(2), reason: why);
            expect('$result', isNot(contains('SignOut')), reason: why);
            expect('$result', isNot(contains('Blocked')), reason: why);
            final saved = await store.load('item');
            expect(saved?.idempotencyKey, 'key', reason: 'state kept: $why');
          }
        }
      },
    );

    test(
      'a_static_bearer_asks_the_probe_only_for_unauthenticated_not_step_up',
      () async {
        for (final (type, asks) in [
          ('urn:stube:problem:unauthenticated', 1),
          ('urn:stube:problem:step-up-required', 0),
        ]) {
          server = FakeUploadServer();
          server.intercept = (r) =>
              r.method == 'PATCH' ? _problem(401, type) : null;
          await store.clear('item');
          var asked = 0;

          final result = await ResumableUploader(
            client: StubeClient(
              baseUrl: Uri.parse('https://home.example.org'),
              bearerToken: () => 'static',
              httpClient: server.client,
            ),
            store: store,
            chunkBytes: 4,
            newIdempotencyKey: () => 'key',
            session: () async {
              asked++;
              return UploadSession.alive;
            },
          ).upload(itemKey: 'item', blake3: _hash, size: 10, source: source);

          expect(
            (result as UploadFailure).kind,
            UploadFailureKind.authRetry,
            reason: type,
          );
          expect(asked, asks, reason: type);
          expect(server.requests('PATCH'), hasLength(1), reason: type);
        }
      },
    );
  });
}
