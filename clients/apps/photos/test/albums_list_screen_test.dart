import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

void main() {
  late Directory locks;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-albums');
  });

  tearDown(() async {
    await locks.delete(recursive: true);
  });

  Future<AccountSession> session(
    WidgetTester tester, {
    String account = subject,
    String token = accessToken,
  }) async {
    final server = serverAt(home);
    final tokens = TokenManager.forAccount(
      server: server.origin,
      accountId: account,
      secrets: FakeSecrets(),
      httpClient: MockClient((_) async => http.Response('{}', 500)),
      tokenEndpoint: server.metadata!.tokenEndpoint,
      clientId: 'stube-app-photos',
      lockDirectory: locks,
    );
    await tester.runAsync(
      () => tokens.adopt(
        TokenSet(
          accessToken: token,
          refreshToken: 'refresh-$account',
          expiresAt: DateTime.now().add(const Duration(hours: 1)),
          scopes: const ['photos:read'],
        ),
        SignedInAccount(
          subject: account,
          sessionId: 'session-$account',
          household: 'stube:identity:household:home',
        ),
        server: server.origin,
      ),
    );
    return AccountSession(
      record: AccountRecord(
        server: Uri.parse(home),
        accountId: account,
        name: account == subject ? 'Alex' : 'Sam',
      ),
      server: server,
      tokens: tokens,
    );
  }

  Future<void> pump(
    WidgetTester tester,
    AccountSession session,
    http.Client client,
  ) => tester.pumpWidget(
    MaterialApp(
      theme: StubeTheme.light(),
      home: SignedInScreen(session: session, httpClient: client),
    ),
  );

  Map<String, Object?> album(String id, String title) => {
    'count': 3,
    'description': '',
    'id': id,
    'role': 'owner',
    'shared': false,
    'title': title,
    'updated_at': '2026-01-01T00:00:00Z',
  };

  http.Response page(List<Map<String, Object?>> items, {String? cursor}) =>
      http.Response(
        jsonEncode({'items': items, 'next_cursor': cursor}),
        200,
        headers: {'content-type': 'application/json'},
      );

  Future<void> tapAndSettle(WidgetTester tester, Finder target) async {
    await tester.tap(target);
    await tester.pump();
    await settle(tester);
  }

  testWidgets('loads_owner_albums_by_cursor', (tester) async {
    final requests = <http.Request>[];
    final client = MockClient((request) async {
      requests.add(request);
      return page([album('a1', 'Family')], cursor: 'next-1');
    });
    final active = await session(tester);
    await pump(tester, active, client);
    await settle(tester);

    expect(find.text('Family'), findsOneWidget);
    expect(requests, hasLength(1));
    expect(requests.single.url.path, '/api/photos/v1/albums');
    expect(requests.single.url.queryParameters['filter'], 'owned');
    expect(requests.single.headers['authorization'], 'Bearer $accessToken');
    await tapAndSettle(tester, find.text('Load more albums'));
    expect(requests.last.url.queryParameters['cursor'], 'next-1');
    client.close();
  });

  testWidgets(
    'empty_owner_list_shows_standalone_state_without_create_affordance',
    (tester) async {
      final client = MockClient((_) async => page([]));
      await pump(tester, await session(tester), client);
      await settle(tester);
      expect(find.text('No albums yet'), findsOneWidget);
      expect(find.textContaining('Create'), findsNothing);
      expect(find.text('Load more albums'), findsNothing);
      client.close();
    },
  );

  testWidgets('denied_list_shows_problem_and_retry', (tester) async {
    var denied = true;
    var unauthenticated = false;
    final client = MockClient(
      (_) async => unauthenticated
          ? http.Response(
              jsonEncode({
                'type': 'urn:stube:problem:unauthenticated',
                'title': 'Sign in required',
                'status': 401,
              }),
              401,
              headers: {'content-type': 'application/problem+json'},
            )
          : denied
          ? http.Response(
              jsonEncode({
                'type': 'urn:stube:problem:forbidden',
                'title': 'Access denied',
                'status': 403,
              }),
              403,
              headers: {'content-type': 'application/problem+json'},
            )
          : page([album('a1', 'Family')]),
    );
    await pump(tester, await session(tester), client);
    await settle(tester);
    expect(find.text('Access denied'), findsOneWidget);
    expect(find.text('Retry'), findsOneWidget);
    denied = false;
    await tapAndSettle(tester, find.text('Retry'));
    expect(find.text('Family'), findsOneWidget);
    unauthenticated = true;
    await tapAndSettle(tester, find.byTooltip('Refresh albums'));
    expect(find.text('Family'), findsNothing);
    expect(find.text('Sign in required'), findsOneWidget);
    expect(find.text('Sign out'), findsOneWidget);
    client.close();
  });

  testWidgets('retry_loads_failed_page', (tester) async {
    var secondPageFails = true;
    final client = MockClient((request) async {
      if (request.url.queryParameters['cursor'] == 'next') {
        if (secondPageFails) return http.Response('offline', 503);
        return page([album('a2', 'Trips')]);
      }
      return page([album('a1', 'Family')], cursor: 'next');
    });
    await pump(tester, await session(tester), client);
    await settle(tester);
    await tapAndSettle(tester, find.text('Load more albums'));
    expect(find.text('Family'), findsOneWidget);
    expect(find.text('Retry'), findsOneWidget);
    secondPageFails = false;
    await tapAndSettle(tester, find.text('Retry'));
    expect(find.text('Trips'), findsOneWidget);
    client.close();
  });

  testWidgets('revocation_removes_album_access', (tester) async {
    var visible = true;
    final client = MockClient(
      (_) async => page(visible ? [album('a1', 'Family')] : []),
    );
    await pump(tester, await session(tester), client);
    await settle(tester);
    expect(find.text('Family'), findsOneWidget);
    visible = false;
    await tapAndSettle(tester, find.byTooltip('Refresh albums'));
    expect(find.text('Family'), findsNothing);
    expect(find.text('No albums yet'), findsOneWidget);
    client.close();
  });

  Future<void> switchWithPendingOldPage(
    WidgetTester tester, {
    required bool holdNewFirstPage,
  }) async {
    final oldPage = Completer<http.Response>();
    final newPage = Completer<http.Response>();
    final client = MockClient((request) async {
      if (request.headers['authorization'] == 'Bearer $accessToken') {
        if (request.url.queryParameters['cursor'] != null) {
          return oldPage.future;
        }
        return page([album('a1', 'Old account')], cursor: 'old-cursor');
      }
      return holdNewFirstPage
          ? newPage.future
          : page([album('b1', 'New account')]);
    });
    final first = await session(tester);
    final second = await session(
      tester,
      account: 'stube:identity:account:sam',
      token: 'access-sam',
    );
    await pump(tester, first, client);
    await settle(tester);
    expect(find.text('Old account'), findsOneWidget);
    await tester.tap(find.text('Load more albums'));
    await tester.pump();
    await pump(tester, second, client);
    await tester.pump();
    if (holdNewFirstPage) {
      expect(find.text('Old account'), findsNothing);
      expect(find.text('Load more albums'), findsNothing);
      expect(find.byType(StubeLoading), findsOneWidget);
    }
    oldPage.complete(page([album('late', 'Late old result')]));
    await tester.pump();
    expect(find.text('Late old result'), findsNothing);
    if (holdNewFirstPage) {
      expect(find.byType(StubeLoading), findsOneWidget);
      newPage.complete(page([album('b1', 'New account')]));
    }
    await settle(tester);
    expect(find.text('New account'), findsOneWidget);
    client.close();
  }

  testWidgets('account_switch_clears_pages_and_cursor_before_first_page', (
    tester,
  ) async {
    await switchWithPendingOldPage(tester, holdNewFirstPage: true);
  });

  testWidgets('late_old_page_after_switch_is_ignored', (tester) async {
    await switchWithPendingOldPage(tester, holdNewFirstPage: false);
  });
}
