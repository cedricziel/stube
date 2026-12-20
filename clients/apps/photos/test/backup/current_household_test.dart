// The household an account's token is bound to now (`GET /api/v1/me/households`, the entry that
// is `current`), as the one-call reader that registration and the start of a run ask: reused
// from `MyHouseholdsClient`, bound to one session, and an answer that arrives after the session
// changed is never handed on. Synthetic transport only.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/backup/current_household.dart';
import 'package:stube_core/stube_core.dart';

import '../support/app_fixture.dart' show FakeSecrets;

final _origin = Uri.parse('https://home.example.test');
const _alex = 'stube:identity:account:alex';
const _bo = 'stube:identity:account:bo';
const _home = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008';
const _cabin = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60009';
const _flat = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60010';

Map<String, Object?> _entry(String id, {bool current = false}) => {
  'id': id,
  'name': 'name of $id',
  'role': 'member',
  'current': current,
};

http.Response _page(List<Map<String, Object?>> items, [String? next]) =>
    http.Response(
      jsonEncode({'items': items, 'next_cursor': next}),
      200,
      headers: {'content-type': 'application/json'},
    );

http.Response _problem(int status) => http.Response(
  jsonEncode({
    'type': 'urn:stube:problem:test',
    'title': 'Test',
    'status': status,
  }),
  status,
  headers: {'content-type': 'application/problem+json'},
);

void main() {
  late Directory dir;
  late List<http.BaseRequest> requests;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('household');
    requests = [];
  });
  tearDown(() => dir.deleteSync(recursive: true));

  Future<AccountSession> sessionFor(String account, String token) async {
    final tokens = TokenManager.forAccount(
      secrets: FakeSecrets(),
      accountId: account,
      server: _origin,
      tokenEndpoint: Uri.parse('https://home.example.test/token'),
      clientId: 'stube-app-photos',
      lockDirectory: dir,
      httpClient: MockClient((_) async => http.Response('{}', 500)),
    );
    await tokens.adopt(
      TokenSet(
        accessToken: token,
        refreshToken: 'refresh-$token',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      SignedInAccount(subject: account, sessionId: 'session-$token'),
      server: _origin,
    );
    return AccountSession(
      record: AccountRecord(server: _origin, accountId: account),
      server: Server(
        origin: _origin,
        info: ServerInfo(name: 'Home', version: '1', modules: const {}),
      ),
      tokens: tokens,
    );
  }

  Future<String?> Function() readerOver(
    AccountSession session,
    Future<http.Response> Function(http.Request) answer, {
    bool Function()? isCurrent,
  }) => currentHouseholdReader(
    session: session,
    httpClient: MockClient((request) async {
      requests.add(request);
      return answer(request);
    }),
    isCurrent: isCurrent ?? () => true,
    onAuthenticationFailure: (_) async {},
  );

  group('the current household', () {
    test('is_the_one_entry_marked_current_for_this_account', () async {
      final session = await sessionFor(_alex, 'alex-token');

      final id = await readerOver(
        session,
        (_) async => _page([
          _entry(_cabin),
          _entry(_home, current: true),
          _entry(_flat),
        ]),
      )();

      expect(id, _home);
      expect(requests.single.url.origin, 'https://home.example.test');
      expect(requests.single.url.path, '/api/v1/me/households');
      expect(requests.single.headers['authorization'], 'Bearer alex-token');
    });

    test('is_found_on_a_later_page', () async {
      final session = await sessionFor(_alex, 'alex-token');

      final id = await readerOver(
        session,
        (r) async => r.url.queryParameters['cursor'] == null
            ? _page([_entry(_cabin)], 'p2')
            : _page([_entry(_home, current: true)]),
      )();

      expect(id, _home);
      expect(requests, hasLength(2));
    });

    test('none_current_is_no_answer', () async {
      final session = await sessionFor(_alex, 'alex-token');
      for (final items in [
        <Map<String, Object?>>[],
        [_entry(_home), _entry(_cabin)],
      ]) {
        expect(await readerOver(session, (_) async => _page(items))(), isNull);
      }
    });

    test('several_current_is_ambiguous_and_no_answer', () async {
      final session = await sessionFor(_alex, 'alex-token');

      final id = await readerOver(
        session,
        (_) async => _page([
          _entry(_home, current: true),
          _entry(_cabin, current: true),
        ]),
      )();

      expect(id, isNull);
    });

    test('the_same_household_twice_is_still_ambiguous', () async {
      final session = await sessionFor(_alex, 'alex-token');

      final id = await readerOver(
        session,
        (_) async =>
            _page([_entry(_home, current: true), _entry(_home, current: true)]),
      )();

      expect(id, isNull);
    });

    test('a_blank_id_is_no_answer', () async {
      final session = await sessionFor(_alex, 'alex-token');
      for (final blank in ['', '   ']) {
        expect(
          await readerOver(
            session,
            (_) async => _page([_entry(blank, current: true)]),
          )(),
          isNull,
        );
      }
    });
  });

  group('when the server does not answer with one', () {
    test(
      'a_refusal_or_an_expired_session_throws_and_gives_no_household',
      () async {
        final session = await sessionFor(_alex, 'alex-token');
        for (final status in [401, 403, 500, 503]) {
          await expectLater(
            readerOver(session, (_) async => _problem(status))(),
            throwsA(isA<Object>()),
            reason: 'status $status',
          );
        }
      },
    );

    test('a_lost_connection_throws', () async {
      final session = await sessionFor(_alex, 'alex-token');

      await expectLater(
        readerOver(session, (_) async => throw http.ClientException('down'))(),
        throwsA(isA<http.ClientException>()),
      );
    });

    test(
      'an_expired_session_without_a_confirmed_revocation_leaves_the_account',
      () async {
        final session = await sessionFor(_alex, 'alex-token');
        final ended = <AccountSession>[];
        final read = currentHouseholdReader(
          session: session,
          httpClient: MockClient((_) async => _problem(401)),
          isCurrent: () => true,
          onAuthenticationFailure: (s) async => ended.add(s),
        );

        await expectLater(read(), throwsA(isA<Object>()));
        // The refresh endpoint of the test answers 500: not a confirmed revocation, so the
        // account stays; the point is that no household was returned.
        expect(ended, isEmpty);
      },
    );
  });

  group('a session that changes', () {
    test('before_the_read_asks_nothing', () async {
      final session = await sessionFor(_alex, 'alex-token');

      final id = await readerOver(
        session,
        (_) async => _page([_entry(_home, current: true)]),
        isCurrent: () => false,
      )();

      expect(id, isNull);
      expect(requests, isEmpty);
    });

    test('while_the_answer_is_delayed_the_old_answer_is_dropped', () async {
      final session = await sessionFor(_alex, 'alex-token');
      var current = true;
      final answer = Completer<http.Response>();
      final asked = Completer<void>();
      final reading = readerOver(session, (_) {
        asked.complete();
        return answer.future;
      }, isCurrent: () => current)();
      await asked.future;

      current = false;
      answer.complete(_page([_entry(_home, current: true)]));

      expect(await reading, isNull);
    });

    test(
      'while_the_error_is_delayed_it_is_not_reported_for_the_new_session',
      () async {
        final session = await sessionFor(_alex, 'alex-token');
        var current = true;
        final answer = Completer<http.Response>();
        final asked = Completer<void>();
        final reading = readerOver(session, (_) {
          asked.complete();
          return answer.future;
        }, isCurrent: () => current)();
        await asked.future;

        current = false;
        answer.complete(_problem(500));

        expect(await reading, isNull);
      },
    );

    test('between_pages_no_token_goes_to_the_next_request', () async {
      final session = await sessionFor(_alex, 'alex-token');
      var current = true;
      final first = Completer<http.Response>();
      final asked = Completer<void>();
      final reading = readerOver(session, (r) {
        if (r.url.queryParameters['cursor'] == null) {
          asked.complete();
          return first.future;
        }
        return Future.value(_page([_entry(_cabin, current: true)]));
      }, isCurrent: () => current)();
      await asked.future;

      current = false;
      first.complete(_page([_entry(_home)], 'p2'));

      expect(await reading, isNull);
      expect(
        requests.skip(1).map((r) => r.headers['authorization']),
        everyElement(isNull),
        reason: 'no token of the ended session was sent again',
      );
    });
  });

  group('two accounts', () {
    test(
      'each_gets_its_own_household_and_only_its_own_token_is_sent',
      () async {
        final alex = await sessionFor(_alex, 'alex-token');
        final bo = await sessionFor(_bo, 'bo-token');
        Future<http.Response> byToken(http.Request r) async {
          await Future<void>.delayed(Duration.zero);
          return switch (r.headers['authorization']) {
            'Bearer alex-token' => _page([_entry(_home, current: true)]),
            'Bearer bo-token' => _page([_entry(_cabin, current: true)]),
            _ => _problem(401),
          };
        }

        final both = await Future.wait([
          readerOver(alex, byToken)(),
          readerOver(bo, byToken)(),
        ]);

        expect(both, [_home, _cabin]);
        expect(requests.map((r) => r.headers['authorization']).toSet(), {
          'Bearer alex-token',
          'Bearer bo-token',
        });
      },
    );

    test('one_account_ending_does_not_touch_the_other', () async {
      final alex = await sessionFor(_alex, 'alex-token');
      final bo = await sessionFor(_bo, 'bo-token');
      var alexCurrent = true;
      final release = Completer<void>();
      Future<http.Response> byToken(http.Request r) async {
        await release.future;
        return r.headers['authorization'] == 'Bearer alex-token'
            ? _page([_entry(_home, current: true)])
            : _page([_entry(_cabin, current: true)]);
      }

      final reads = Future.wait([
        readerOver(alex, byToken, isCurrent: () => alexCurrent)(),
        readerOver(bo, byToken)(),
      ]);
      await Future<void>.delayed(Duration.zero);

      alexCurrent = false;
      release.complete();

      expect(await reads, [null, _cabin]);
    });

    test(
      'a_reader_is_bound_to_its_session_and_never_asks_for_another',
      () async {
        final alex = await sessionFor(_alex, 'alex-token');
        await sessionFor(_bo, 'bo-token');

        await readerOver(
          alex,
          (_) async => _page([_entry(_home, current: true)]),
        )();

        expect(
          requests.map((r) => r.headers['authorization']),
          everyElement('Bearer alex-token'),
        );
      },
    );
  });
}
