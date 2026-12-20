// The cancel of one server upload for one signed-in account session: one DELETE over the
// account's own server with its token while the session is current, and nothing else.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

class _Store implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

const _path = '/api/v1/uploads/00000000-0000-4000-8000-0000000000aa';
const _secret = 'secret-marker-4711';

http.Response _problem(
  int status,
  String type, {
  Map<String, String> headers = const {},
  String detail = '',
}) => http.Response(
  jsonEncode({
    'type': type,
    'title': 'Title',
    'status': status,
    'detail': detail,
  }),
  status,
  headers: {'content-type': 'application/problem+json', ...headers},
);

void main() {
  late Directory temp;
  late AccountSession session;
  late List<http.BaseRequest> seen;
  late int refreshes;
  late http.Response Function(http.Request) answer;
  late Object? transportError;
  var current = true;

  Future<AccountSession> openSession({
    bool withToken = true,
    String token = 'active-token',
  }) async {
    final origin = Uri.parse('https://home.example.test');
    final tokens = TokenManager.forAccount(
      secrets: _Store(),
      accountId: 'stube:identity:account:alex',
      server: origin,
      tokenEndpoint: Uri.parse('https://home.example.test/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      httpClient: MockClient((_) async {
        refreshes++;
        return http.Response('{}', 500);
      }),
    );
    if (withToken) {
      await tokens.adopt(
        TokenSet(
          accessToken: token,
          refreshToken: 'refresh-token',
          expiresAt: DateTime.now().add(const Duration(hours: 1)),
          scopes: const ['openid'],
        ),
        const SignedInAccount(
          subject: 'stube:identity:account:alex',
          sessionId: 'session-1',
        ),
        server: origin,
      );
    }
    return AccountSession(
      record: AccountRecord(
        server: origin,
        accountId: 'stube:identity:account:alex',
      ),
      server: Server(
        origin: origin,
        info: ServerInfo(name: 'Home', version: '1', modules: const {}),
      ),
      tokens: tokens,
    );
  }

  UploadCanceller canceller() => UploadCanceller.forSession(
    session,
    httpClient: MockClient((request) async {
      seen.add(request);
      final error = transportError;
      if (error != null) throw error;
      return answer(request);
    }),
    isCurrent: () => current,
  );

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('upload-canceller');
    seen = [];
    refreshes = 0;
    current = true;
    transportError = null;
    answer = (_) => http.Response('', 204);
    session = await openSession();
  });

  tearDown(() => temp.delete(recursive: true));

  group('the request', () {
    test(
      'is one DELETE of the route with the session token and nothing else',
      () async {
        final result = await canceller().cancel(_path);

        expect(result.kind, UploadCancelKind.cancelled);
        expect(result.done, isTrue);
        expect(seen, hasLength(1));
        final request = seen.single as http.Request;
        expect(request.method, 'DELETE');
        expect(request.url.toString(), 'https://home.example.test$_path');
        expect(request.headers['authorization'], 'Bearer active-token');
        expect(request.headers.containsKey('idempotency-key'), isFalse);
        expect(request.bodyBytes, isEmpty);
        expect(request.followRedirects, isFalse);
      },
    );

    test(
      'is made again for a second call, and the second finds nothing open',
      () async {
        final c = canceller();
        var calls = 0;
        answer = (_) => calls++ == 0
            ? http.Response('', 204)
            : _problem(404, 'urn:stube:problem:not-found');

        final first = await c.cancel(_path);
        final second = await c.cancel(_path);

        expect(first.kind, UploadCancelKind.cancelled);
        expect(second.kind, UploadCancelKind.notOpen);
        expect(second.done, isTrue);
        expect(seen, hasLength(2));
      },
    );
  });

  group('what counts as done', () {
    test('the exact 404 not-found is done', () async {
      answer = (_) => _problem(404, 'urn:stube:problem:not-found');

      final result = await canceller().cancel(_path);

      expect(result.kind, UploadCancelKind.notOpen);
      expect(result.done, isTrue);
      expect(result.status, 404);
      expect(result.problemType, 'urn:stube:problem:not-found');
    });

    for (final (label, response) in <(String, http.Response Function())>[
      ('a 404 of another type', () => _problem(404, 'urn:stube:problem:other')),
      ('a 404 that is no problem', () => http.Response('', 404)),
      ('a 200', () => http.Response('', 200)),
      ('a 403', () => _problem(403, 'urn:stube:problem:forbidden')),
      (
        'a 403 household-required',
        () => _problem(403, 'urn:stube:problem:household-required'),
      ),
      ('a 409', () => _problem(409, 'urn:stube:problem:conflict')),
      ('a 500', () => _problem(500, 'urn:stube:problem:internal')),
      ('a 503', () => http.Response('', 503)),
      (
        'a redirect',
        () => http.Response(
          '',
          302,
          headers: {'location': 'https://elsewhere.test/x'},
        ),
      ),
    ]) {
      test('$label is not done, with its status only', () async {
        answer = (_) => response();

        final result = await canceller().cancel(_path);

        expect(result.kind, UploadCancelKind.refused);
        expect(result.done, isFalse);
        expect(seen, hasLength(1), reason: 'nothing is retried or followed');
      });
    }

    test('a 429 carries its Retry-After and nothing is retried', () async {
      answer = (_) => _problem(
        429,
        'urn:stube:problem:rate-limited',
        headers: {'retry-after': '7'},
      );

      final result = await canceller().cancel(_path);

      expect(result.kind, UploadCancelKind.refused);
      expect(result.status, 429);
      expect(result.problemType, 'urn:stube:problem:rate-limited');
      expect(result.retryAfter, const Duration(seconds: 7));
      expect(seen, hasLength(1));
    });

    test(
      'a Retry-After that is negative or longer than a day is dropped',
      () async {
        answer = (_) => _problem(
          429,
          'urn:stube:problem:rate-limited',
          headers: {'retry-after': '-5'},
        );
        expect((await canceller().cancel(_path)).retryAfter, isNull);
        answer = (_) => _problem(
          429,
          'urn:stube:problem:rate-limited',
          headers: {'retry-after': '999999'},
        );
        expect((await canceller().cancel(_path)).retryAfter, isNull);
      },
    );

    test('a dropped connection is a failure after one request', () async {
      transportError = http.ClientException('connection reset by $_secret');

      final result = await canceller().cancel(_path);

      expect(result.kind, UploadCancelKind.failed);
      expect(result.done, isFalse);
      expect(seen, hasLength(1), reason: 'no retry of a dropped connection');
    });
  });

  group('a refused token', () {
    test('is a result, not a throw, and is never refreshed', () async {
      answer = (_) => _problem(401, 'urn:stube:problem:unauthenticated');

      final result = await canceller().cancel(_path);

      expect(result.kind, UploadCancelKind.refused);
      expect(result.status, 401);
      expect(result.problemType, 'urn:stube:problem:unauthenticated');
      expect(refreshes, 0, reason: 'no refresh');
      expect(seen, hasLength(1), reason: 'no replay with another token');
    });

    test('a step-up demand is a result and starts nothing', () async {
      answer = (_) => _problem(401, 'urn:stube:problem:step-up-required');

      final result = await canceller().cancel(_path);

      expect(result.kind, UploadCancelKind.refused);
      expect(result.status, 401);
      expect(refreshes, 0);
    });

    test('ends no session', () async {
      answer = (_) => _problem(401, 'urn:stube:problem:unauthenticated');

      await canceller().cancel(_path);
      await canceller().cancel(_path);

      expect(session.tokens.accessToken, 'active-token');
    });
  });

  group('nothing is sent', () {
    for (final path in [
      '',
      '/api/v1/uploads/',
      '/api/v1/uploads/not-a-uuid',
      '/api/v1/uploads/00000000-0000-4000-8000-0000000000AA',
      '/api/v1/uploads/00000000-0000-4000-8000-0000000000aa/',
      '/api/v1/uploads/00000000-0000-4000-8000-0000000000aa?x=1',
      '/api/v1/uploads/00000000-0000-4000-8000-0000000000aa%2f',
      'https://elsewhere.test/api/v1/uploads/00000000-0000-4000-8000-0000000000aa',
      '//elsewhere.test/api/v1/uploads/00000000-0000-4000-8000-0000000000aa',
      '/api/v1/uploads/../uploads/00000000-0000-4000-8000-0000000000aa',
      'api/v1/uploads/00000000-0000-4000-8000-0000000000aa',
    ]) {
      test('for the path "$path"', () async {
        await expectLater(
          canceller().cancel(path),
          throwsA(
            isA<ArgumentError>().having(
              (e) => e.toString(),
              'message',
              isNot(contains('elsewhere')),
            ),
          ),
        );
        expect(seen, isEmpty);
      });
    }

    test('when the session is not the current one', () async {
      current = false;

      final result = await canceller().cancel(_path);

      expect(result.kind, UploadCancelKind.stale);
      expect(result.done, isFalse);
      expect(seen, isEmpty);
    });

    test('when the session holds no token', () async {
      session = await openSession(withToken: false);

      final result = await canceller().cancel(_path);

      expect(result.kind, UploadCancelKind.noToken);
      expect(result.done, isFalse);
      expect(
        seen,
        isEmpty,
        reason: 'a request without Authorization is never made',
      );
    });

    test(
      'when the session stops being current right after the check',
      () async {
        var asked = 0;
        final c = UploadCanceller.forSession(
          session,
          httpClient: MockClient((request) async {
            seen.add(request);
            return http.Response('', 204);
          }),
          // True for the call's own check, false for the token read of the request.
          isCurrent: () => asked++ == 0,
        );

        final result = await c.cancel(_path);

        expect(result.kind, isNot(UploadCancelKind.cancelled));
        expect(
          seen,
          isEmpty,
          reason: 'no token, so no request reaches the transport',
        );
      },
    );
  });

  // The access token is whatever the manager holds: `adopt` and a refresh store any string,
  // so the canceller itself must refuse a credential it cannot send as a bearer token.
  group('a token that is not a usable bearer credential', () {
    final bearer = RegExp(r'^Bearer [\x21-\x7e]+$');

    test(
      'is held as it is by the manager, so nothing upstream stops it',
      () async {
        for (final token in ['', '   ', '\t', '\n', ' tok ']) {
          final held = await openSession(token: token);
          expect(held.tokens.accessToken, token);
        }
      },
    );

    final unusable = <String, String>{
      'empty': '',
      'a space': ' ',
      'spaces': '     ',
      'a tab': '\t',
      'a newline': '\n',
      'every kind of whitespace': ' \t\r\n\u000b\f ',
      'a padded token': ' real-token ',
      'a trailing newline': 'real-token\n',
      'an inner space': 'real token',
      'a header split': 'real-token\r\nX-Evil: 1',
      'a control character': 'real\u0000token',
      'a non-ASCII character': 'real-tök',
    };
    for (final entry in unusable.entries) {
      test('${entry.key} is noToken and nothing is dispatched', () async {
        session = await openSession(token: entry.value);

        final result = await canceller().cancel(_path);

        expect(result.kind, UploadCancelKind.noToken);
        expect(result.done, isFalse);
        expect(result.toString(), isNot(contains('real')));
        expect(
          seen.map((r) => r.headers['authorization']),
          isEmpty,
          reason:
              'no request, and never one with a blank or altered credential',
        );
      });
    }

    test('a usable token is sent byte for byte, never trimmed', () async {
      for (final token in ['a.b-c_d~e+f/g==', 'x', 'A' * 2000]) {
        seen.clear();
        session = await openSession(token: token);

        final result = await canceller().cancel(_path);

        expect(result.kind, UploadCancelKind.cancelled);
        expect(seen.single.headers['authorization'], 'Bearer $token');
      }
    });

    // The token is read once for the check and once for the request: a manager that changes it
    // in between (a refresh, a sign-out) must still never put a blank credential on the wire.
    for (final later in ['', '   ', '\t', 'x y', 'a\r\nb']) {
      test('${jsonEncode(later)} read after the check is never sent', () async {
        final tokens = _ScriptedTokens(['active-token'], later);
        final scripted = AccountSession(
          record: session.record,
          server: session.server,
          tokens: tokens,
        );
        final c = UploadCanceller.forSession(
          scripted,
          httpClient: MockClient((request) async {
            seen.add(request);
            return http.Response('', 204);
          }),
          isCurrent: () => true,
        );

        final result = await c.cancel(_path);

        expect(result.kind, isNot(UploadCancelKind.cancelled));
        for (final request in seen) {
          expect(request.headers['authorization'], matches(bearer));
        }
        expect(seen, isEmpty);
      });
    }

    test(
      'every request that reaches the transport carries a well formed bearer',
      () async {
        await canceller().cancel(_path);
        for (final request in seen) {
          expect(request.headers['authorization'], matches(bearer));
        }
      },
    );
  });

  group('what a result says', () {
    test('holds no body, header, URL, token or exception text', () async {
      answer = (_) => _problem(
        500,
        'urn:stube:problem:internal',
        headers: {'x-secret': _secret, 'set-cookie': _secret},
        detail: 'token $_secret at https://home.example.test$_path',
      );
      final refused = await canceller().cancel(_path);
      transportError = http.ClientException('failed for $_secret');
      final failed = await canceller().cancel(_path);
      answer = (_) => _problem(500, 'https://evil.test/$_secret');
      transportError = null;
      final strange = await canceller().cancel(_path);

      for (final result in [refused, failed, strange]) {
        final text = [
          result.toString(),
          '${result.kind}',
          '${result.status}',
          '${result.problemType}',
          '${result.retryAfter}',
        ].join(' ');
        expect(text, isNot(contains(_secret)));
        expect(text, isNot(contains('active-token')));
        expect(text, isNot(contains('home.example.test')));
        expect(text, isNot(contains(_path)));
      }
      expect(
        strange.problemType,
        isNull,
        reason: 'only a Stube problem URN is kept',
      );
    });

    test('a 401 whose body holds a secret leaks none of it', () async {
      answer = (_) => _problem(
        401,
        'urn:stube:problem:unauthenticated',
        detail: 'Bearer active-token $_secret',
      );

      final result = await canceller().cancel(_path);

      expect('$result ${result.problemType}', isNot(contains(_secret)));
      expect('$result', isNot(contains('active-token')));
    });
  });
}

/// A token manager whose access token is [first] on its first reads, then [later].
final class _ScriptedTokens implements TokenManager {
  _ScriptedTokens(this._first, this._later);

  final List<String> _first;
  final String _later;
  int _reads = 0;

  @override
  String? get accessToken => _reads < _first.length ? _first[_reads++] : _later;

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      throw UnsupportedError('${invocation.memberName}');
}
