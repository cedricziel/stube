import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_list_line.dart';
import 'support/album_session.dart';
import 'support/app_fixture.dart';
import 'support/edit_album.dart';
import 'support/jpeg_fixtures.dart';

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
    FakeSecrets? secrets,
    http.Client? tokenClient,
    DateTime? expiresAt,
    DateTime Function()? clock,
  }) async {
    final server = serverAt(home);
    final tokenClock = clock ?? DateTime.now;
    final tokens = TokenManager.forAccount(
      server: server.origin,
      accountId: account,
      secrets: secrets ?? FakeSecrets(),
      httpClient:
          tokenClient ?? MockClient((_) async => http.Response('{}', 500)),
      tokenEndpoint: server.metadata!.tokenEndpoint,
      clientId: 'stube-app-photos',
      lockDirectory: locks,
      clock: tokenClock,
    );
    await tester.runAsync(
      () => tokens.adopt(
        TokenSet(
          accessToken: token,
          refreshToken: 'refresh-$account',
          expiresAt: expiresAt ?? tokenClock().add(const Duration(hours: 1)),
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

  http.Response unauthenticated() => http.Response(
    jsonEncode({
      'type': 'urn:stube:problem:unauthenticated',
      'title': 'Sign in required',
      'status': 401,
    }),
    401,
    headers: {'content-type': 'application/problem+json'},
  );

  Future<void> pump(
    WidgetTester tester,
    AccountSession session,
    http.Client client, {
    bool Function(AccountSession session)? isSessionActive,
    Future<void> Function(AccountSession session)? onAuthenticationFailure,
    DateTime Function()? now,
    DateTime? Function(AccountSession session)? retryDeadline,
    void Function(AccountSession session, DateTime deadline)? onRetryAfter,
  }) => tester.pumpWidget(
    MaterialApp(
      theme: StubeTheme.light(),
      home: SignedInScreen(
        session: session,
        httpClient: NoHouseholdOwner(client),
        isSessionActive: isSessionActive ?? (_) => true,
        onAuthenticationFailure: onAuthenticationFailure ?? (_) async {},
        now: now,
        retryDeadline: retryDeadline,
        onRetryAfter: onRetryAfter,
      ),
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
    await tester.ensureVisible(target);
    await tester.pump();
    await tester.tap(target);
    await tester.pump();
    await settle(tester);
  }

  Future<void> loadAlbums(WidgetTester tester) => settle(tester);

  testWidgets('the_new_album_page_has_boxed_fields_and_full_width_buttons', (
    tester,
  ) async {
    final client = MockClient((_) async => page([album('a1', 'Family')]));
    addTearDown(client.close);
    await pump(tester, await session(tester), client);
    await loadAlbums(tester);
    await tapAndSettle(tester, find.text('New album'));

    for (final label in ['Album name', 'Description']) {
      expect(
        tester
            .widget<InputDecorator>(
              find.descendant(
                of: find.widgetWithText(TextField, label),
                matching: find.byType(InputDecorator),
              ),
            )
            .decoration
            .border,
        isA<OutlineInputBorder>(),
        reason: label,
      );
    }
    final create = tester.getRect(find.widgetWithText(FilledButton, 'Create'));
    final cancel = tester.getRect(find.widgetWithText(TextButton, 'Cancel'));
    final name = tester.getRect(find.widgetWithText(TextField, 'Album name'));
    for (final button in [create, cancel]) {
      expect(button.left, name.left);
      expect(button.right, name.right);
    }
    expect(create.bottom, lessThanOrEqualTo(cancel.top));
  });

  testWidgets('delete_album_stands_apart_in_the_danger_colour', (tester) async {
    const uuid = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
    final client = MockClient((request) async {
      final item = album('stube:photos:album:$uuid', 'Family');
      if (request.url.path.endsWith('/albums')) return page([item]);
      if (request.url.path.endsWith('/assets')) return page([]);
      return http.Response(
        jsonEncode({
          ...item,
          'created_at': '2026-01-01T00:00:00Z',
          'sort': 'taken_desc',
          'revision': 2,
        }),
        200,
        headers: {'content-type': 'application/json'},
      );
    });
    addTearDown(client.close);
    await pump(tester, await session(tester), client);
    await loadAlbums(tester);
    await openAlbumEditor(tester, 'Family', () => settle(tester));
    final theme = Theme.of(tester.element(find.text('Delete album')));
    final tokens = theme.extension<StubeTokens>()!;
    final error = theme.colorScheme.error;

    final delete = find.widgetWithText(TextButton, 'Delete album');
    expect(
      tester.widget<TextButton>(delete).style!.foregroundColor!.resolve({}),
      error,
    );
    final cancel = find.widgetWithText(TextButton, 'Cancel');
    expect(
      tester.getRect(delete).top - tester.getRect(cancel).bottom,
      greaterThanOrEqualTo(tokens.space6),
    );

    await tapAndSettle(tester, delete);
    final yes = find.widgetWithText(FilledButton, 'Delete');
    expect(
      tester.widget<FilledButton>(yes).style!.backgroundColor!.resolve({}),
      error,
    );
    expect(
      tester.getRect(yes).width,
      tester.getRect(find.widgetWithText(TextButton, 'Cancel')).width,
    );
  });

  testWidgets('rename_refuses_a_mismatched_album_before_editing', (
    tester,
  ) async {
    const uuid = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
    final client = MockClient((request) async {
      expect(request.method, 'GET');
      if (request.url.path.endsWith('/albums')) {
        return page([album('stube:photos:album:$uuid', 'Family')]);
      }
      if (request.url.path.endsWith('/assets')) return page([]);
      expect(request.url.path, '/api/photos/v1/albums/$uuid');
      return http.Response(
        jsonEncode({
          ...album(
            'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7',
            'Other album',
          ),
          'created_at': '2026-01-01T00:00:00Z',
          'sort': 'taken_desc',
          'revision': 2,
        }),
        200,
        headers: {'content-type': 'application/json'},
      );
    });
    await pump(tester, await session(tester), client);
    await loadAlbums(tester);
    await openAlbumEditor(tester, 'Family', () => tester.pumpAndSettle());
    expect(find.text('Other album'), findsNothing);
    expect(find.byType(EditableText), findsNothing);
    expect(find.text('Save'), findsNothing);
    expect(find.text('Retry'), findsOneWidget);
  });

  testWidgets('album_sort_preserves_pages', (tester) async {
    final requests = <http.Request>[];
    final client = MockClient((request) async {
      requests.add(request);
      return requests.length == 1
          ? page([
              album('a1', 'Winter trip'),
              album('a2', 'Family'),
            ], cursor: 'next-1')
          : page([album('a3', 'autumn trip')]);
    });
    addTearDown(client.close);
    await pump(tester, await session(tester), client);
    await loadAlbums(tester);
    await sortAlbums(tester, 'Name');
    await tester.enterText(find.byType(TextField), 'trip');
    await tester.pump();
    await tapAndSettle(tester, find.text('Load more albums'));
    expect(requests.last.url.queryParameters['cursor'], 'next-1');
    // Covers read across, then down.
    bool before(String a, String b) {
      final first = tester.getTopLeft(find.text(a));
      final second = tester.getTopLeft(find.text(b));
      return first.dy < second.dy ||
          first.dy == second.dy && first.dx < second.dx;
    }

    expect(before('autumn trip', 'Winter trip'), isTrue);
    await sortAlbums(tester, 'Recent');
    expect(before('Winter trip', 'autumn trip'), isTrue);
    expect(find.text('Family'), findsNothing);
    expect(requests, hasLength(2));
  });

  testWidgets('album_filter_go_rechecks_new_pages', (tester) async {
    final requests = <http.Request>[];
    final client = MockClient((request) async {
      requests.add(request);
      return requests.length == 1
          ? page([album('a1', 'Family')], cursor: 'next-1')
          : page([album('a2', 'Family trip')]);
    });
    addTearDown(client.close);
    await pump(tester, await session(tester), client);
    await loadAlbums(tester);
    final field = find.byType(TextField);
    await tester.enterText(field, 'family');
    await tester.pump();
    final submit = tester.widget<TextField>(field).onSubmitted!;
    await tapAndSettle(tester, find.text('Load more albums'));
    expect(tester.widget<TextField>(field).onSubmitted, isNull);
    submit('family');
    await tester.pumpAndSettle();
    expect(find.text('Family trip'), findsOneWidget);
    expect(find.byTooltip('Back to Albums'), findsNothing);
    expect(requests, hasLength(2));
  });

  testWidgets('album_find_after_switch', (tester) async {
    // Enough albums to have a filter.
    final client = MockClient(
      (_) async =>
          page([for (var i = 0; i < 12; i++) album('a$i', 'Album $i')]),
    );
    addTearDown(client.close);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: SignedInScreen(
          session: await session(tester),
          httpClient: NoHouseholdOwner(client),
          isSessionActive: (_) => true,
          onAuthenticationFailure: (_) async {},
          libraryContentBuilder: (_) => const Text('Timeline'),
        ),
      ),
    );
    await tapAndSettle(tester, find.text('Albums'));
    await loadAlbums(tester);
    for (var visit = 0; visit < 2; visit++) {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await settle(tester);
      expect(
        tester
            .widget<EditableText>(find.byType(EditableText))
            .focusNode
            .hasFocus,
        isTrue,
        reason: 'visit $visit',
      );
      await tapAndSettle(tester, find.text('Library'));
      await tapAndSettle(tester, find.text('Albums'));
    }
  });

  testWidgets('album_filter_keeps_cursor', (tester) async {
    Future<void> checkBlankName() async {
      await tapAndSettle(tester, find.text('New album'));
      expect(
        tester
            .widget<TextField>(find.widgetWithText(TextField, 'Album name'))
            .controller!
            .text,
        isEmpty,
      );
      await tapAndSettle(tester, find.text('Cancel'));
    }

    final requests = <http.Request>[];
    final client = MockClient((request) async {
      requests.add(request);
      return requests.length == 1
          ? page([album('a1', 'Family')], cursor: 'next-1')
          : page([album('a2', 'Summer trip')]);
    });
    addTearDown(client.close);
    await pump(tester, await session(tester), client);
    await loadAlbums(tester);
    await tester.enterText(find.byType(TextField), '  tRiP  ');
    await tester.pump();
    expect(find.text('Family'), findsNothing);
    expect(find.text('No matching albums'), findsOneWidget);
    expect(requests, hasLength(1));
    await checkBlankName();
    await tapAndSettle(tester, find.text('Load more albums'));
    expect(requests.last.url.queryParameters['cursor'], 'next-1');
    expect(requests.last.url.toString(), isNot(contains('tRiP')));
    expect(find.text('Summer trip'), findsOneWidget);
    expect(find.text('Family'), findsNothing);
    await checkBlankName();
    await tapAndSettle(tester, find.byTooltip('Clear search'));
    expect(find.text('Family'), findsOneWidget);
    expect(find.text('Summer trip'), findsOneWidget);
    expect(requests, hasLength(2));
  });

  testWidgets('loads_owner_albums_by_cursor', (tester) async {
    final requests = <http.Request>[];
    final client = MockClient((request) async {
      requests.add(request);
      return page([album('a1', 'Family')], cursor: 'next-1');
    });
    final active = await session(tester);
    await pump(tester, active, client);
    await loadAlbums(tester);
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

  testWidgets('refresh_failure_retains_pages_and_retry_replaces_from_first', (
    tester,
  ) async {
    final requests = <http.Request>[];
    var call = 0;
    final client = MockClient((request) async {
      requests.add(request);
      call++;
      return switch (call) {
        1 => page([album('one', 'First page')], cursor: 'page-2'),
        2 => page([album('two', 'Second page')], cursor: 'page-3'),
        3 => http.Response(
          jsonEncode({
            'type': 'urn:stube:problem:unavailable',
            'title': 'Try again',
            'status': 503,
          }),
          503,
          headers: {'content-type': 'application/problem+json'},
        ),
        _ => page([album('new', 'Updated first page')], cursor: 'new-page-2'),
      };
    });
    await pump(tester, await session(tester), client);
    await loadAlbums(tester);
    await tapAndSettle(tester, find.text('Load more albums'));
    expect(find.text('First page'), findsOneWidget);
    expect(find.text('Second page'), findsOneWidget);

    await chooseRefreshAlbums(tester);
    await settle(tester);
    expect(find.text('First page'), findsOneWidget);
    expect(find.text('Second page'), findsOneWidget);
    expect(find.text('Load more albums'), findsNothing);
    expect(find.text('Retry'), findsOneWidget);
    await tester.drag(find.byType(ListView), const Offset(0, -240));
    await tester.pumpAndSettle();
    await tapAndSettle(tester, find.text('Retry'));

    expect(requests, hasLength(4));
    expect(requests[2].url.queryParameters['cursor'], isNull);
    expect(requests[3].url.queryParameters['cursor'], isNull);
    expect(find.text('Updated first page'), findsOneWidget);
    expect(find.text('First page'), findsNothing);
    expect(find.text('Second page'), findsNothing);
    await tapAndSettle(tester, find.text('Load more albums'));
    expect(requests.last.url.queryParameters['cursor'], 'new-page-2');
    client.close();
  });

  testWidgets(
    'empty_owner_list_shows_standalone_state_without_create_affordance',
    (tester) async {
      var titles = <Map<String, Object?>>[];
      final client = MockClient((_) async => page(titles));
      await pump(tester, await session(tester), client);
      await loadAlbums(tester);
      await settle(tester);
      expect(find.text('No albums yet'), findsOneWidget);
      expect(find.textContaining('Create'), findsNothing);
      expect(find.text('Load more albums'), findsNothing);
      expect(await canRefreshAlbums(tester), isTrue);
      titles = [album('a2', 'Newly shared')];
      await chooseRefreshAlbums(tester);
      await settle(tester);
      expect(find.text('Newly shared'), findsOneWidget);
      client.close();
    },
  );

  testWidgets('denied_list_shows_problem_and_retry', (tester) async {
    var denied = true;
    var unauthenticated = false;
    final tokenClient = MockClient(
      (_) async => http.Response(
        jsonEncode({
          'access_token': 'access-refreshed',
          'refresh_token': 'refresh-rotated',
          'expires_in': 3600,
        }),
        200,
      ),
    );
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
    await pump(
      tester,
      await session(tester, tokenClient: tokenClient),
      client,
      now: tester.binding.clock.now,
    );
    await loadAlbums(tester);
    await settle(tester);
    expect(find.text('Access denied'), findsOneWidget);
    expect(find.text('Retry'), findsOneWidget);
    denied = false;
    await tapAndSettle(tester, find.text('Retry'));
    expect(find.text('Family'), findsOneWidget);
    unauthenticated = true;
    await chooseRefreshAlbums(tester);
    await settle(tester);
    expect(find.text('Family'), findsNothing);
    expect(find.text('Sign in required'), findsOneWidget);
    await tester.scrollUntilVisible(
      find.text('Sign out'),
      -100,
      scrollable: find.byType(Scrollable).first,
    );
    expect(find.text('Sign out'), findsOneWidget);
    tokenClient.close();
    client.close();
  });

  testWidgets('sign_out_and_licences_are_reachable_on_a_small_phone_at_2x', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(320, 480);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final client = MockClient((_) async => page([album('a1', 'Family')]));
    await pump(tester, await session(tester), client);
    await loadAlbums(tester);
    final list = find.byType(Scrollable).first;

    await tester.scrollUntilVisible(
      find.text('Licences'),
      200,
      scrollable: list,
    );
    await tester.ensureVisible(find.text('Licences'));
    await tester.pumpAndSettle();
    expect(find.text('Licences').hitTestable(), findsOneWidget);
    await tester.scrollUntilVisible(
      find.text('Sign out'),
      -200,
      scrollable: list,
    );
    // The first scroll can stop short while the list is still measuring.
    await tester.ensureVisible(find.text('Sign out'));
    await tester.pumpAndSettle();
    expect(find.text('Sign out').hitTestable(), findsOneWidget);
    expect(tester.takeException(), isNull);
    client.close();
  });

  testWidgets('retry_after_is_scoped_to_account_across_rebuilds', (
    tester,
  ) async {
    final deadlines = <String, DateTime>{};
    final alex = await session(tester, account: 'stube:identity:account:alex');
    final bea = await session(tester, account: 'stube:identity:account:bea');
    var requests = 0;
    final client = MockClient((_) async {
      requests++;
      return http.Response(
        jsonEncode({
          'type': 'urn:stube:problem:forbidden',
          'title': 'Denied',
          'status': 403,
        }),
        403,
        headers: {
          'content-type': 'application/problem+json',
          'retry-after': '30',
        },
      );
    });
    DateTime? deadline(AccountSession value) =>
        deadlines[value.record.accountKey];
    void remember(AccountSession value, DateTime valueDeadline) {
      deadlines.update(
        value.record.accountKey,
        (old) => old.isAfter(valueDeadline) ? old : valueDeadline,
        ifAbsent: () => valueDeadline,
      );
    }

    await pump(
      tester,
      alex,
      client,
      now: tester.binding.clock.now,
      retryDeadline: deadline,
      onRetryAfter: remember,
    );
    await loadAlbums(tester);
    await settle(tester);
    expect(requests, 1);
    final retryButton = find.ancestor(
      of: find.text('Retry'),
      matching: find.byType(TextButton),
    );
    expect(tester.widget<TextButton>(retryButton).onPressed, isNull);

    await pump(
      tester,
      bea,
      client,
      now: tester.binding.clock.now,
      retryDeadline: deadline,
      onRetryAfter: remember,
    );
    await loadAlbums(tester);
    await settle(tester);
    expect(requests, 2);

    await pump(
      tester,
      alex,
      client,
      now: tester.binding.clock.now,
      retryDeadline: deadline,
      onRetryAfter: remember,
    );
    expect(
      requests,
      2,
      reason: 'Alex remains gated after the widget is recreated',
    );
    await tester.pump(const Duration(seconds: 31));
    await loadAlbums(tester);
    await settle(tester);
    expect(requests, 3);
    client.close();
  });

  testWidgets('refresh_then_replay_401_signs_out_only_the_expired_account', (
    tester,
  ) async {
    final secrets = FakeSecrets();
    final tokenRequests = <http.Request>[];
    final tokenClient = MockClient((request) async {
      tokenRequests.add(request);
      return http.Response(
        jsonEncode({
          'access_token': 'access-refreshed',
          'refresh_token': 'refresh-rotated',
          'expires_in': 3600,
        }),
        200,
      );
    });
    final expired = await session(
      tester,
      secrets: secrets,
      tokenClient: tokenClient,
    );
    final other = await session(
      tester,
      account: 'stube:identity:account:bea',
      token: 'access-bea',
      secrets: secrets,
    );
    final storage = FileAccountStorage(File('${locks.path}/accounts.json'));
    await tester.runAsync(() async {
      await storage.upsert(expired.record);
      await storage.upsert(other.record);
    });
    final accountSessions = AccountSessions(
      base: locks,
      secrets: secrets,
      hooks: const AccountSignOutHooks.none(),
      httpClient: MockClient((_) async => http.Response('{}', 404)),
    );
    final requests = <http.Request>[];
    var signOutCalls = 0;
    AccountSession? expiredByAuth;
    final client = MockClient((request) async {
      requests.add(request);
      return unauthenticated();
    });
    await pump(
      tester,
      expired,
      client,
      onAuthenticationFailure: (session) async {
        signOutCalls++;
        expiredByAuth = session;
      },
    );
    await loadAlbums(tester);

    expect(tokenRequests, hasLength(1));
    expect(requests.map((request) => request.headers['authorization']), [
      'Bearer $accessToken',
      'Bearer access-refreshed',
    ]);
    expect(signOutCalls, 1);
    expect(identical(expiredByAuth, expired), isTrue);
    final outcome = await tester.runAsync(
      () => accountSessions.signOut(expiredByAuth!),
    );
    expect(outcome, isA<AccountSignedOut>());
    expect(expired.tokens.accessToken, isNull);
    expect(other.tokens.accessToken, 'access-bea');
    expect(
      await secrets.read(refreshTokenKey(expired.record.accountKey)),
      isNull,
    );
    expect(
      await secrets.read(refreshTokenKey(other.record.accountKey)),
      'refresh-stube:identity:account:bea',
    );
    final remaining = (await tester.runAsync(storage.load))!;
    expect(remaining.map((record) => record.accountKey), [
      other.record.accountKey,
    ]);
    tokenClient.close();
    client.close();
  });

  testWidgets('invalid_grant_before_request_uses_sdk_revocation_signal', (
    tester,
  ) async {
    final secrets = FakeSecrets();
    final tokenClient = MockClient(
      (_) async => http.Response(
        jsonEncode({'error': 'invalid_grant'}),
        400,
        headers: {'content-type': 'application/json'},
      ),
    );
    final active = await session(
      tester,
      secrets: secrets,
      tokenClient: tokenClient,
      expiresAt: DateTime.now().subtract(const Duration(minutes: 1)),
    );
    var apiRequests = 0;
    var signOutCalls = 0;
    final client = MockClient((_) async {
      apiRequests++;
      return page([album('never', 'Should not load')]);
    });
    await pump(
      tester,
      active,
      client,
      onAuthenticationFailure: (session) async {
        signOutCalls++;
        expect(identical(session, active), isTrue);
      },
    );
    await loadAlbums(tester);
    expect(apiRequests, 0);
    expect(active.tokens.serverConfirmedRevocation, isTrue);
    expect(signOutCalls, 1);
    expect(
      await secrets.read(refreshTokenKey(active.record.accountKey)),
      isNull,
    );
    tokenClient.close();
    client.close();
  });

  testWidgets('invalid_grant_during_auth_handler_refresh_signs_out', (
    tester,
  ) async {
    final secrets = FakeSecrets();
    final tokenClient = MockClient(
      (_) async => http.Response(
        jsonEncode({'error': 'invalid_grant'}),
        400,
        headers: {'content-type': 'application/json'},
      ),
    );
    final active = await session(
      tester,
      secrets: secrets,
      tokenClient: tokenClient,
    );
    var apiRequests = 0;
    var signOutCalls = 0;
    final client = MockClient((_) async {
      apiRequests++;
      return unauthenticated();
    });
    await pump(
      tester,
      active,
      client,
      onAuthenticationFailure: (session) async {
        signOutCalls++;
        expect(identical(session, active), isTrue);
      },
    );
    await loadAlbums(tester);
    expect(apiRequests, 1);
    expect(active.tokens.serverConfirmedRevocation, isTrue);
    expect(signOutCalls, 1);
    expect(
      await secrets.read(refreshTokenKey(active.record.accountKey)),
      isNull,
    );
    tokenClient.close();
    client.close();
  });

  testWidgets('temporary_refresh_failure_keeps_session_and_retries', (
    tester,
  ) async {
    final secrets = FakeSecrets();
    var tokenRequests = 0;
    final tokenClient = MockClient((_) async {
      tokenRequests++;
      if (tokenRequests == 1) return http.Response('{}', 500);
      return http.Response(
        jsonEncode({
          'access_token': 'access-recovered',
          'refresh_token': 'refresh-rotated',
          'expires_in': 3600,
        }),
        200,
      );
    });
    final active = await session(
      tester,
      secrets: secrets,
      tokenClient: tokenClient,
      expiresAt: DateTime.now().subtract(const Duration(minutes: 1)),
    );
    var apiRequests = 0;
    var signOutCalls = 0;
    final client = MockClient((request) async {
      apiRequests++;
      expect(request.headers['authorization'], 'Bearer access-recovered');
      return page([album('recovered', 'Recovered albums')]);
    });
    await pump(
      tester,
      active,
      client,
      onAuthenticationFailure: (_) async => signOutCalls++,
    );
    await loadAlbums(tester);
    expect(apiRequests, 0);
    expect(signOutCalls, 0);
    expect(active.tokens.serverConfirmedRevocation, isFalse);
    expect(
      await secrets.read(refreshTokenKey(active.record.accountKey)),
      'refresh-$subject',
    );
    await tapAndSettle(tester, find.text('Retry'));
    expect(tokenRequests, 2);
    expect(apiRequests, 1);
    expect(signOutCalls, 0);
    expect(find.text('Recovered albums'), findsOneWidget);
    tokenClient.close();
    client.close();
  });

  testWidgets(
    'temporary_auth_refresh_failure_keeps_pages_and_retries_failed_cursor',
    (tester) async {
      var now = DateTime.now();
      var tokenRequests = 0;
      final tokenClient = MockClient((_) async {
        tokenRequests++;
        if (tokenRequests == 1) return http.Response('{}', 500);
        return http.Response(
          jsonEncode({
            'access_token': 'access-recovered',
            'refresh_token': 'refresh-rotated',
            'expires_in': 3600,
          }),
          200,
        );
      });
      final active = await session(
        tester,
        tokenClient: tokenClient,
        clock: () => now,
        expiresAt: now.add(const Duration(hours: 1)),
      );
      final requests = <http.Request>[];
      final client = MockClient((request) async {
        requests.add(request);
        return switch (request.url.queryParameters['cursor']) {
          null => page([album('one', 'First page')], cursor: 'page-2'),
          'page-2' => page([album('two', 'Second page')], cursor: 'page-3'),
          'page-3' => page([album('three', 'Third page')]),
          _ => http.Response('{}', 500),
        };
      });
      await pump(
        tester,
        active,
        client,
        now: () => now,
        retryDeadline: (_) => null,
      );
      await loadAlbums(tester);
      await tapAndSettle(tester, find.text('Load more albums'));
      expect(find.text('First page'), findsOneWidget);
      expect(find.text('Second page'), findsOneWidget);

      now = now.add(const Duration(hours: 2));
      expect(active.tokens.accessTokenExpiresAt!.isBefore(now), isTrue);
      expect(
        tester
            .widget<TextButton>(
              find.ancestor(
                of: find.text('Load more albums'),
                matching: find.byType(TextButton),
              ),
            )
            .onPressed,
        isNotNull,
      );
      tester
          .widget<TextButton>(
            find.ancestor(
              of: find.text('Load more albums'),
              matching: find.byType(TextButton),
            ),
          )
          .onPressed!();
      await tester.pump();
      await settle(tester);
      expect(tokenRequests, 1);
      expect(
        requests,
        hasLength(2),
        reason: 'failed refresh sends no album request',
      );
      expect(find.text('First page'), findsOneWidget);
      expect(find.text('Second page'), findsOneWidget);
      expect(find.text('Load more albums'), findsNothing);
      expect(find.text('Retry'), findsOneWidget);

      await tester.drag(find.byType(ListView), const Offset(0, -240));
      await tester.pumpAndSettle();
      await tapAndSettle(tester, find.text('Retry'));
      expect(tokenRequests, 2);
      expect(requests, hasLength(3));
      expect(requests.last.url.queryParameters['cursor'], 'page-3');
      expect(find.text('First page'), findsOneWidget);
      expect(find.text('Second page'), findsOneWidget);
      expect(find.text('Third page'), findsOneWidget);
      tokenClient.close();
      client.close();
    },
  );

  testWidgets(
    'temporary_auth_refresh_failure_keeps_pages_and_retries_first_page',
    (tester) async {
      var now = DateTime.now();
      var tokenRequests = 0;
      final tokenClient = MockClient((_) async {
        tokenRequests++;
        if (tokenRequests == 1) return http.Response('{}', 500);
        return http.Response(
          jsonEncode({
            'access_token': 'access-recovered',
            'refresh_token': 'refresh-rotated',
            'expires_in': 3600,
          }),
          200,
        );
      });
      final active = await session(
        tester,
        tokenClient: tokenClient,
        clock: () => now,
        expiresAt: now.add(const Duration(hours: 1)),
      );
      final requests = <http.Request>[];
      final client = MockClient((request) async {
        requests.add(request);
        if (requests.length == 1) {
          return page([album('one', 'First page')], cursor: 'page-2');
        }
        if (requests.length == 2) {
          return page([album('two', 'Second page')], cursor: 'page-3');
        }
        return page([album('new', 'Updated first page')], cursor: 'new-page-2');
      });
      await pump(tester, active, client);
      await loadAlbums(tester);
      await tapAndSettle(tester, find.text('Load more albums'));
      now = now.add(const Duration(hours: 2));

      await chooseRefreshAlbums(tester);
      await settle(tester);
      expect(tokenRequests, 1);
      expect(
        requests,
        hasLength(2),
        reason: 'failed refresh sends no album request',
      );
      expect(find.text('First page'), findsOneWidget);
      expect(find.text('Second page'), findsOneWidget);

      await tester.drag(find.byType(ListView), const Offset(0, -240));
      await tester.pumpAndSettle();
      await tapAndSettle(tester, find.text('Retry'));
      expect(tokenRequests, 2);
      expect(requests, hasLength(3));
      expect(requests.last.url.queryParameters['cursor'], isNull);
      expect(find.text('Updated first page'), findsOneWidget);
      expect(find.text('First page'), findsNothing);
      expect(find.text('Second page'), findsNothing);
      expect(find.text('Load more albums'), findsOneWidget);
      tokenClient.close();
      client.close();
    },
  );

  testWidgets('keystore_read_failure_before_request_keeps_failed_cursor', (
    tester,
  ) async {
    var now = DateTime.now();
    final secrets = FakeSecrets();
    var tokenRequests = 0;
    final tokenClient = MockClient((_) async {
      tokenRequests++;
      return http.Response(
        jsonEncode({
          'access_token': 'access-recovered',
          'refresh_token': 'refresh-rotated',
          'expires_in': 3600,
        }),
        200,
      );
    });
    final active = await session(
      tester,
      secrets: secrets,
      tokenClient: tokenClient,
      clock: () => now,
      expiresAt: now.add(const Duration(hours: 1)),
    );
    final requests = <http.Request>[];
    final client = MockClient((request) async {
      requests.add(request);
      return switch (request.url.queryParameters['cursor']) {
        null => page([album('one', 'First page')], cursor: 'page-2'),
        'page-2' => page([album('two', 'Second page')], cursor: 'page-3'),
        'page-3' => page([album('three', 'Third page')]),
        _ => http.Response('{}', 500),
      };
    });
    await pump(tester, active, client, now: () => now);
    await loadAlbums(tester);
    await tapAndSettle(tester, find.text('Load more albums'));
    now = now.add(const Duration(hours: 2));
    secrets.failReads = true;
    tester
        .widget<TextButton>(
          find.ancestor(
            of: find.text('Load more albums'),
            matching: find.byType(TextButton),
          ),
        )
        .onPressed!();
    await tester.pump();
    await settle(tester);
    expect(tokenRequests, 0);
    expect(requests, hasLength(2));
    expect(find.text('First page'), findsOneWidget);
    expect(find.text('Second page'), findsOneWidget);
    secrets.failReads = false;
    await tester.drag(find.byType(ListView), const Offset(0, -240));
    await tester.pumpAndSettle();
    await tapAndSettle(tester, find.text('Retry'));
    expect(tokenRequests, 1);
    expect(requests, hasLength(3));
    expect(requests.last.url.queryParameters['cursor'], 'page-3');
    expect(find.text('Third page'), findsOneWidget);
    tokenClient.close();
    client.close();
  });

  testWidgets('keystore_read_failure_after_401_keeps_failed_cursor', (
    tester,
  ) async {
    final secrets = FakeSecrets();
    var tokenRequests = 0;
    final tokenClient = MockClient((_) async {
      tokenRequests++;
      return http.Response('{}', 500);
    });
    final active = await session(
      tester,
      secrets: secrets,
      tokenClient: tokenClient,
    );
    final requests = <http.Request>[];
    var pageRetrySucceeds = false;
    final client = MockClient((request) async {
      requests.add(request);
      if (request.url.queryParameters['cursor'] == null) {
        return page([album('one', 'First page')], cursor: 'page-2');
      }
      if (!pageRetrySucceeds) return unauthenticated();
      return page([album('two', 'Second page')]);
    });
    await pump(tester, active, client);
    await loadAlbums(tester);
    secrets.failReads = true;
    await tester.ensureVisible(find.text('Load more albums'));
    await tester.pump();
    await tester.tap(find.text('Load more albums'));
    await tester.pump();
    await settle(tester);
    expect(tokenRequests, 0);
    expect(requests, hasLength(2));
    expect(find.text('First page'), findsOneWidget);
    expect(find.text('Retry'), findsOneWidget);

    secrets.failReads = false;
    pageRetrySucceeds = true;
    await tester.drag(find.byType(ListView), const Offset(0, -240));
    await tester.pumpAndSettle();
    await tapAndSettle(tester, find.text('Retry'));
    expect(tokenRequests, 0);
    expect(requests, hasLength(3));
    expect(requests.last.url.queryParameters['cursor'], 'page-2');
    expect(find.text('First page'), findsOneWidget);
    expect(find.text('Second page'), findsOneWidget);
    tokenClient.close();
    client.close();
  });

  testWidgets('oauth_failure_after_page_401_retains_and_retries_cursor', (
    tester,
  ) async {
    var tokenRequests = 0;
    final tokenClient = MockClient((_) async {
      tokenRequests++;
      if (tokenRequests == 1) return http.Response('{}', 500);
      return http.Response(
        jsonEncode({
          'access_token': 'access-recovered',
          'refresh_token': 'refresh-rotated',
          'expires_in': 3600,
        }),
        200,
      );
    });
    final requests = <http.Request>[];
    final client = MockClient((request) async {
      requests.add(request);
      if (request.headers['authorization'] == 'Bearer access-recovered') {
        return page([album('three', 'Recovered third page')]);
      }
      return switch (request.url.queryParameters['cursor']) {
        null => page([album('one', 'First page')], cursor: 'page-2'),
        'page-2' when requests.length == 2 => page([
          album('two', 'Second page'),
        ], cursor: 'page-3'),
        'page-3' => unauthenticated(),
        _ => unauthenticated(),
      };
    });
    final active = await session(tester, tokenClient: tokenClient);
    await pump(tester, active, client);
    await loadAlbums(tester);
    await tapAndSettle(tester, find.text('Load more albums'));
    await tester.drag(find.byType(ListView), const Offset(0, -240));
    await tester.pumpAndSettle();
    await tapAndSettle(tester, find.text('Load more albums'));
    expect(tokenRequests, 1);
    expect(requests, hasLength(3));
    expect(requests[2].url.queryParameters['cursor'], 'page-3');
    expect(find.text('First page'), findsOneWidget);
    expect(find.text('Second page'), findsOneWidget);

    await tester.drag(find.byType(ListView), const Offset(0, -240));
    await tester.pumpAndSettle();
    await tapAndSettle(tester, find.text('Retry'));
    expect(tokenRequests, 2);
    expect(requests, hasLength(5));
    expect(requests[3].url.queryParameters['cursor'], 'page-3');
    expect(requests[4].url.queryParameters['cursor'], 'page-3');
    expect(find.text('First page'), findsOneWidget);
    expect(find.text('Second page'), findsOneWidget);
    expect(find.text('Recovered third page'), findsOneWidget);
    tokenClient.close();
    client.close();
  });

  testWidgets(
    'oauth_failure_after_refresh_401_retains_and_retries_first_page',
    (tester) async {
      var tokenRequests = 0;
      final tokenClient = MockClient((_) async {
        tokenRequests++;
        if (tokenRequests == 1) return http.Response('{}', 500);
        return http.Response(
          jsonEncode({
            'access_token': 'access-recovered',
            'refresh_token': 'refresh-rotated',
            'expires_in': 3600,
          }),
          200,
        );
      });
      final requests = <http.Request>[];
      final client = MockClient((request) async {
        requests.add(request);
        if (request.headers['authorization'] == 'Bearer access-recovered') {
          return page([
            album('new', 'Updated first page'),
          ], cursor: 'new-page-2');
        }
        return switch (request.url.queryParameters['cursor']) {
          null when requests.length == 1 => page([
            album('one', 'First page'),
          ], cursor: 'page-2'),
          'page-2' => page([album('two', 'Second page')], cursor: 'page-3'),
          null => unauthenticated(),
          _ => http.Response('{}', 500),
        };
      });
      final active = await session(tester, tokenClient: tokenClient);
      await pump(tester, active, client);
      await loadAlbums(tester);
      await tapAndSettle(tester, find.text('Load more albums'));
      await chooseRefreshAlbums(tester);
      await settle(tester);
      expect(tokenRequests, 1);
      expect(requests, hasLength(3));
      expect(requests[2].url.queryParameters['cursor'], isNull);
      expect(find.text('First page'), findsOneWidget);
      expect(find.text('Second page'), findsOneWidget);

      await tester.drag(find.byType(ListView), const Offset(0, -240));
      await tester.pumpAndSettle();
      await tapAndSettle(tester, find.text('Retry'));
      expect(tokenRequests, 2);
      expect(requests, hasLength(5));
      expect(requests[3].url.queryParameters['cursor'], isNull);
      expect(requests[4].url.queryParameters['cursor'], isNull);
      expect(find.text('Updated first page'), findsOneWidget);
      expect(find.text('First page'), findsNothing);
      expect(find.text('Second page'), findsNothing);
      tokenClient.close();
      client.close();
    },
  );

  testWidgets('stale_load_more_is_ignored_during_and_after_first_page_retry', (
    tester,
  ) async {
    final pendingRefresh = Completer<http.Response>();
    final requests = <http.Request>[];
    final client = MockClient((request) async {
      requests.add(request);
      if (requests.length == 1) {
        return page([album('one', 'First page')], cursor: 'next');
      }
      if (requests.length == 2) return pendingRefresh.future;
      if (request.url.queryParameters['cursor'] != null) {
        return page([album('unexpected', 'Unexpected page')]);
      }
      return page([album('new', 'Updated first page')]);
    });
    await pump(tester, await session(tester), client);
    await loadAlbums(tester);
    final staleLoadMore = tester
        .widget<TextButton>(
          find.ancestor(
            of: find.text('Load more albums'),
            matching: find.byType(TextButton),
          ),
        )
        .onPressed!;
    await chooseRefreshAlbums(tester);
    await tester.pump();
    await settle(tester, done: () => requests.length == 2);
    staleLoadMore();
    await tester.pump();
    expect(requests, hasLength(2));

    pendingRefresh.complete(
      http.Response(
        jsonEncode({
          'type': 'urn:stube:problem:unavailable',
          'title': 'Try again',
          'status': 503,
        }),
        503,
        headers: {'content-type': 'application/problem+json'},
      ),
    );
    await settle(tester);
    expect(find.text('First page'), findsOneWidget);
    staleLoadMore();
    await tester.pump();
    expect(requests, hasLength(2));

    await tester.drag(find.byType(ListView), const Offset(0, -240));
    await tester.pumpAndSettle();
    await tapAndSettle(tester, find.text('Retry'));
    expect(requests, hasLength(3));
    expect(requests.last.url.queryParameters['cursor'], isNull);
    expect(find.text('Updated first page'), findsOneWidget);
    expect(find.text('Unexpected page'), findsNothing);
    client.close();
  });

  Future<void> staleReplayDoesNotSignOutReplacement(
    WidgetTester tester, {
    required bool sameAccount,
  }) async {
    final secrets = FakeSecrets();
    final replayStarted = Completer<void>();
    final replay = Completer<http.Response>();
    final tokenClient = MockClient(
      (_) async => http.Response(
        jsonEncode({
          'access_token': 'access-refreshed',
          'refresh_token': 'refresh-rotated',
          'expires_in': 3600,
        }),
        200,
      ),
    );
    final old = await session(
      tester,
      secrets: secrets,
      tokenClient: tokenClient,
    );
    final replacement = await session(
      tester,
      account: sameAccount ? subject : 'stube:identity:account:bea',
      token: 'access-new',
      secrets: secrets,
    );
    final storage = FileAccountStorage(File('${locks.path}/accounts.json'));
    await tester.runAsync(() async {
      await storage.upsert(old.record);
      await storage.upsert(replacement.record);
    });
    final client = MockClient((request) async {
      switch (request.headers['authorization']) {
        case 'Bearer $accessToken':
          return unauthenticated();
        case 'Bearer access-refreshed':
          if (!replayStarted.isCompleted) replayStarted.complete();
          return replay.future;
        case 'Bearer access-new':
          return page([album('new', 'Replacement account')]);
        default:
          return http.Response('unexpected token', 500);
      }
    });
    var active = old;
    var signOutCalls = 0;
    await pump(
      tester,
      old,
      client,
      isSessionActive: (candidate) => identical(active, candidate),
      onAuthenticationFailure: (session) async {
        signOutCalls++;
      },
    );
    await loadAlbums(tester);
    await settle(tester, done: () => replayStarted.isCompleted);
    expect(replayStarted.isCompleted, isTrue);

    active = replacement;
    await pump(
      tester,
      replacement,
      client,
      isSessionActive: (candidate) => identical(active, candidate),
      onAuthenticationFailure: (session) async {
        signOutCalls++;
      },
    );
    await loadAlbums(tester);
    replay.complete(unauthenticated());
    await tester.pump();
    await settle(tester);

    expect(signOutCalls, 0);
    expect(replacement.tokens.accessToken, 'access-new');
    expect(
      await secrets.read(refreshTokenKey(replacement.record.accountKey)),
      sameAccount ? 'refresh-rotated' : 'refresh-stube:identity:account:bea',
    );
    expect(
      (await tester.runAsync(storage.load))!.map((record) => record.accountKey),
      sameAccount
          ? [replacement.record.accountKey]
          : [old.record.accountKey, replacement.record.accountKey],
    );
    tokenClient.close();
    client.close();
  }

  testWidgets('old_account_replay_after_switch_cannot_end_new_session', (
    tester,
  ) async {
    await staleReplayDoesNotSignOutReplacement(tester, sameAccount: false);
  });

  testWidgets('old_account_replay_after_same_account_replacement_is_ignored', (
    tester,
  ) async {
    await staleReplayDoesNotSignOutReplacement(tester, sameAccount: true);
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
    await loadAlbums(tester);
    await settle(tester);
    await tapAndSettle(tester, find.text('Load more albums'));
    expect(find.text('Family'), findsOneWidget);
    expect(find.text('Retry'), findsOneWidget);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pump();
    expect(
      tester.widget<EditableText>(find.byType(EditableText)).focusNode.hasFocus,
      isTrue,
    );
    secondPageFails = false;
    await tapAndSettle(tester, find.text('Retry'));
    expect(find.text('Family'), findsOneWidget);
    expect(find.text('Trips'), findsOneWidget);
    client.close();
  });

  testWidgets('page_retry_after_gates_same_cursor_without_load_more', (
    tester,
  ) async {
    final alex = await session(tester);
    final bea = await session(
      tester,
      account: 'stube:identity:account:bea',
      token: 'access-bea',
    );
    final deadlines = <String, DateTime>{};
    DateTime? retryDeadline(AccountSession value) =>
        deadlines[value.record.accountKey];
    void rememberRetryAfter(AccountSession value, DateTime deadline) {
      deadlines.update(
        value.record.accountKey,
        (old) => old.isAfter(deadline) ? old : deadline,
        ifAbsent: () => deadline,
      );
    }

    final requests = <http.Request>[];
    final client = MockClient((request) async {
      requests.add(request);
      if (request.url.queryParameters['cursor'] == null) {
        return page([album('a1', 'Family')], cursor: 'next');
      }
      if (requests.length == 2) {
        return http.Response(
          jsonEncode({
            'type': 'urn:stube:problem:rate-limited',
            'title': 'Slow down',
            'status': 429,
          }),
          429,
          headers: {
            'content-type': 'application/problem+json',
            'retry-after': '30',
          },
        );
      }
      return page([album('a2', 'Trips')]);
    });
    await pump(
      tester,
      alex,
      client,
      now: tester.binding.clock.now,
      retryDeadline: retryDeadline,
      onRetryAfter: rememberRetryAfter,
    );
    await loadAlbums(tester);
    await settle(tester);
    await tapAndSettle(tester, find.text('Load more albums'));

    expect(find.text('Retry in 30 s'), findsOneWidget);
    expect(deadlines[alex.record.accountKey], isNotNull);
    expect(deadlines[bea.record.accountKey], isNull);
    expect(find.text('Load more albums'), findsNothing);
    expect(await canRefreshAlbums(tester), isFalse);
    // Looking into the menu took some of the thirty seconds.
    await tester.pump(const Duration(milliseconds: 28200));
    expect(find.text('Retry in 1 s'), findsOneWidget);
    expect(requests, hasLength(2));
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('Retry'), findsOneWidget);
    await tapAndSettle(tester, find.text('Retry'));
    expect(requests, hasLength(3));
    expect(requests.last.url.queryParameters['cursor'], 'next');
    expect(find.text('Trips'), findsOneWidget);
    client.close();
  });

  testWidgets('late_retry_deadline_callback_after_dispose_is_safe', (
    tester,
  ) async {
    final pendingPage = Completer<http.Response>();
    final client = MockClient((request) async {
      if (request.url.queryParameters['cursor'] == null) {
        return page([album('one', 'First page')], cursor: 'next');
      }
      return pendingPage.future;
    });
    final active = await session(tester);
    final deadlines = <String, DateTime>{};
    await pump(
      tester,
      active,
      client,
      now: tester.binding.clock.now,
      retryDeadline: (session) => deadlines[session.record.accountKey],
      onRetryAfter: (session, deadline) =>
          deadlines[session.record.accountKey] = deadline,
    );
    await loadAlbums(tester);
    await tester.ensureVisible(find.text('Load more albums'));
    await tester.pump();
    await tester.tap(find.text('Load more albums'));
    await tester.pump();
    pendingPage.complete(
      http.Response(
        jsonEncode({
          'type': 'urn:stube:problem:rate-limited',
          'title': 'Slow down',
          'status': 429,
        }),
        429,
        headers: {
          'content-type': 'application/problem+json',
          'retry-after': '30',
        },
      ),
    );
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 50)),
    );
    expect(deadlines[active.record.accountKey], isNotNull);
    await tester.pumpWidget(const SizedBox());
    await tester.pump();
    client.close();
  });

  testWidgets('revocation_removes_album_access', (tester) async {
    var visible = true;
    final client = MockClient(
      (_) async => page(visible ? [album('a1', 'Family')] : []),
    );
    await pump(tester, await session(tester), client);
    await loadAlbums(tester);
    await settle(tester);
    expect(find.text('Family'), findsOneWidget);
    visible = false;
    await chooseRefreshAlbums(tester);
    await settle(tester);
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
    await loadAlbums(tester);
    await settle(tester);
    expect(find.text('Old account'), findsOneWidget);
    await tester.ensureVisible(find.text('Load more albums'));
    await tester.pump();
    await tester.tap(find.text('Load more albums'));
    await tester.pump();
    await pump(tester, second, client);
    await tester.pump();
    expect(find.text('Old account'), findsNothing);
    expect(find.text('Load more albums'), findsNothing);
    if (holdNewFirstPage) {
      // The host list was scrolled further than the new list is tall.
      await tester.pump(const Duration(seconds: 1));
      expect(find.byType(StubeLoading), findsOneWidget);
    } else {
      await loadAlbums(tester);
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

  testWidgets('linked_album_opens_when_the_wait_ends', (tester) async {
    const id = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
    final account = await session(tester);
    DateTime now() => tester.binding.clock.now();
    final until = now().add(const Duration(seconds: 2));
    final reads = <String>[];
    final client = MockClient((request) async {
      reads.add(request.url.path);
      return http.Response(
        jsonEncode({
          'id': id,
          'role': 'owner',
          'title': 'Hillside',
          'description': '',
          'revision': 1,
          'sort': 'taken_desc',
          'created_at': '2026-01-01T00:00:00Z',
          'updated_at': '2026-01-01T00:00:00Z',
          'items': <Object>[],
        }),
        200,
        headers: {'content-type': 'application/json'},
      );
    });
    addTearDown(client.close);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: OwnerAlbumsSection(
            openAlbumId: id,
            session: account,
            httpClient: NoHouseholdOwner(client),
            isSessionActive: (_) => true,
            onAuthenticationFailure: (_) async {},
            retryDeadline: (_) => until,
            onRetryAfter: (_, _) {},
            now: now,
          ),
        ),
      ),
    );
    await tester.pump(const Duration(seconds: 1));
    expect(reads, isEmpty);
    for (var i = 0; i < 4; i++) {
      await tester.pump(const Duration(seconds: 1));
    }
    expect(find.text('Hillside'), findsOneWidget);
    expect(reads.first, endsWith('/albums/${id.split(':').last}'));
  });

  testWidgets('albums_are_square_covers_in_two_columns_on_a_phone', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(390, 844);
    addTearDown(tester.view.reset);
    final client = MockClient(
      (_) async => page([
        album('a1', 'Family'),
        {...album('a2', 'Trips'), 'shared': true},
        album('a3', 'Garden'),
      ]),
    );
    addTearDown(client.close);
    await pump(tester, await session(tester), client);
    await loadAlbums(tester);

    Rect cover(String title) => tester.getRect(
      find.descendant(
        of: find.widgetWithText(PhotosAlbumCard, title),
        matching: find.byType(PhotosAlbumCover),
      ),
    );
    expect(cover('Family').width, closeTo(cover('Family').height, 0.1));
    expect(cover('Family').width, greaterThan(150));
    expect(cover('Trips').top, cover('Family').top);
    expect(cover('Trips').left, greaterThan(cover('Family').right));
    expect(cover('Garden').top, greaterThan(cover('Family').bottom));
    expect(find.text('3 items · Shared'), findsOneWidget);
    // Editing is in the album.
    expect(find.byTooltip('Edit album Family'), findsNothing);

    // A pane as wide as a tablet's holds three.
    tester.view.physicalSize = const Size(800, 1000);
    final active = await session(tester);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: SingleChildScrollView(
            child: OwnerAlbumsSection(
              session: active,
              httpClient: NoHouseholdOwner(client),
              isSessionActive: (_) => true,
              onAuthenticationFailure: (_) async {},
              retryDeadline: (_) => null,
              onRetryAfter: (_, _) {},
            ),
          ),
        ),
      ),
    );
    await loadAlbums(tester);
    expect(cover('Garden').top, cover('Family').top);
  });

  testWidgets('albums_are_one_column_on_a_phone_with_large_text', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 2000);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final client = MockClient(
      (_) async => page([album('a1', 'Family'), album('a2', 'Trips')]),
    );
    addTearDown(client.close);
    final active = await session(tester);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: SingleChildScrollView(
            child: OwnerAlbumsSection(
              session: active,
              httpClient: NoHouseholdOwner(client),
              isSessionActive: (_) => true,
              onAuthenticationFailure: (_) async {},
              retryDeadline: (_) => null,
              onRetryAfter: (_, _) {},
            ),
          ),
        ),
      ),
    );
    await loadAlbums(tester);

    Rect card(String title) =>
        tester.getRect(find.widgetWithText(PhotosAlbumCard, title));
    expect(card('Trips').top, greaterThan(card('Family').bottom));
    expect(card('Trips').left, card('Family').left);
    expect(tester.takeException(), isNull);
  });

  testWidgets('each_card_shows_its_own_albums_cover', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(400, 2000);
    addTearDown(tester.view.reset);
    String cover(int i) => '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d$i';
    final asked = <String>[];
    final client = MockClient((request) async {
      if (request.url.path.contains('/thumbnail/')) {
        asked.add(request.url.path);
        return http.Response.bytes(jpegBaseline420, 200);
      }
      return page([
        for (var i = 0; i < 8; i++)
          {
            ...album('a$i', 'Album $i'),
            'cover': 'stube:photos:asset:${cover(i)}',
          },
      ]);
    });
    addTearDown(client.close);
    await pump(tester, await session(tester), client);
    await loadAlbums(tester);
    await loadAlbums(tester);

    expect(asked, [
      for (var i = 0; i < 8; i++)
        '/api/photos/v1/assets/${cover(i)}/thumbnail/thumb',
    ]);
    expect(
      find.descendant(
        of: find.byType(PhotosAlbumCard),
        matching: find.byType(Image),
      ),
      findsNWidgets(8),
    );
  });

  testWidgets('covers_are_read_again_for_another_account', (tester) async {
    const cover = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
    final asked = <String?>[];
    final client = MockClient((request) async {
      if (request.url.path.contains('/thumbnail/')) {
        asked.add(request.headers['authorization']);
        return http.Response.bytes(jpegBaseline420, 200);
      }
      return page([
        {...album('a1', 'Family'), 'cover': 'stube:photos:asset:$cover'},
      ]);
    });
    addTearDown(client.close);
    final first = await session(tester);
    final second = await session(
      tester,
      account: 'stube:identity:account:sam',
      token: 'access-sam',
    );
    // No key: the same section lives on for the other account.
    Future<void> show(AccountSession account) => tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: SingleChildScrollView(
            child: OwnerAlbumsSection(
              session: account,
              httpClient: NoHouseholdOwner(client),
              isSessionActive: (_) => true,
              onAuthenticationFailure: (_) async {},
              retryDeadline: (_) => null,
              onRetryAfter: (_, _) {},
            ),
          ),
        ),
      ),
    );
    await show(first);
    await loadAlbums(tester);
    await loadAlbums(tester);
    expect(asked, ['Bearer $accessToken']);

    await show(second);
    await loadAlbums(tester);
    await loadAlbums(tester);
    expect(asked, ['Bearer $accessToken', 'Bearer access-sam']);
  });

  testWidgets('only_covers_near_the_screen_are_read_and_kept', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(390, 844);
    addTearDown(tester.view.reset);
    String cover(int i) =>
        '018f0f3e-8b2a-7c11-9a4d-${i.toString().padLeft(12, '0')}';
    final asked = <String>{};
    final client = MockClient((request) async {
      if (request.url.path.contains('/thumbnail/')) {
        asked.add(request.url.pathSegments[4]);
        return http.Response.bytes(jpegBaseline420, 200);
      }
      return page([
        for (var i = 0; i < 40; i++)
          {
            ...album('a$i', 'Album $i'),
            'cover': 'stube:photos:asset:${cover(i)}',
          },
      ]);
    });
    addTearDown(client.close);
    await pump(tester, await session(tester), client);
    await loadAlbums(tester);
    await loadAlbums(tester);
    int shown() => find
        .descendant(
          of: find.byType(PhotosAlbumCard, skipOffstage: false),
          matching: find.byType(Image, skipOffstage: false),
        )
        .evaluate()
        .length;

    expect(asked, contains(cover(0)));
    expect(asked, isNot(contains(cover(39))));
    expect(shown(), lessThan(16));

    await tester.ensureVisible(find.text('Album 39'));
    await tester.pump();
    await loadAlbums(tester);
    await loadAlbums(tester);

    expect(asked, contains(cover(39)));
    expect(shown(), lessThan(16));
    expect(
      find.descendant(
        of: find.widgetWithText(PhotosAlbumCard, 'Album 39'),
        matching: find.byType(Image),
      ),
      findsOneWidget,
    );
  });

  testWidgets('the_two_lists_are_chosen_with_the_librarys_pills', (
    tester,
  ) async {
    final asked = <String?>[];
    final client = MockClient((request) async {
      asked.add(request.url.queryParameters['filter']);
      return page([album('a1', 'Family')]);
    });
    addTearDown(client.close);
    await pump(tester, await session(tester), client);
    await loadAlbums(tester);

    ChoiceChip pill(String label) =>
        tester.widget(find.widgetWithText(ChoiceChip, label));
    expect(find.byType(SegmentedButton<bool>), findsNothing);
    expect(pill('My albums').selected, isTrue);
    expect(pill('My albums').showCheckmark, isFalse);
    expect(pill('Shared with me').selected, isFalse);

    await tapAndSettle(tester, find.text('Shared with me'));
    expect(pill('Shared with me').selected, isTrue);
    expect(asked, contains('shared'));
  });
}
