import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:stube_core/stube_core.dart';

import 'support/app_fixture.dart';

const _secondServer = 'https://second.example.org';

class _AppFixture {
  const _AppFixture(this.phone, this.alex, this.bea);

  final Phone phone;
  final AccountSession alex;
  final AccountSession bea;
}

class _Sessions extends AccountSessions {
  _Sessions(Directory base, SecretStore secrets, this.sessions)
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
      );

  final List<AccountSession> sessions;
  String? failRestoreAccount;
  var signOutCalls = 0;

  @override
  Future<SignOutOutcome> signOut(AccountSession session) async {
    signOutCalls++;
    sessions.removeWhere(
      (candidate) => candidate.record.accountKey == session.record.accountKey,
    );
    return const AccountSignedOut(revoked: true);
  }

  @override
  Future<RestoreResult> restore(List<Server> servers) async =>
      RestoreResult(sessions: sessions);

  @override
  Future<RestoreResult> restoreAccount(
    String accountKey,
    List<Server> servers,
  ) async {
    if (accountKey == failRestoreAccount) {
      return RestoreResult(storage: RestoreStorage.unreadable);
    }
    return RestoreResult(
      sessions: [
        for (final session in sessions)
          if (session.record.accountKey == accountKey) session,
      ],
    );
  }
}

void main() {
  testWidgets('signed_in_default_has_no_library_placeholder', (tester) async {
    platform(TargetPlatform.android);
    final fixture = await _phone(tester);
    final client = MockClient((_) async => http.Response('{}', 404));
    await _start(tester, fixture, client);

    expect(find.text('Signed in as Alex'), findsOneWidget);
    expect(find.byType(PhotosLibraryNavigation), findsNothing);
    expect(find.text('Library for Alex'), findsNothing);
    client.close();
  });

  testWidgets(
    'signed_in_navigation_retains_album_cursor_contents_and_scroll_offset',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final semantics = tester.ensureSemantics();
      final fixture = await _phone(tester);
      final requests = <http.Request>[];
      final client = MockClient((request) async {
        requests.add(request);
        if (request.url.path == '/api/photos/v1/albums') {
          final cursor = request.url.queryParameters['cursor'];
          return http.Response(
            jsonEncode({
              'items': cursor == null
                  ? [
                      for (var index = 0; index < 20; index++)
                        {
                          'count': 2,
                          'description': '',
                          'id':
                              '00000000-0000-7000-8000-${(index + 1).toRadixString(16).padLeft(12, '0')}',
                          'role': 'owner',
                          'shared': false,
                          'title': 'Home album $index',
                          'updated_at': '2026-01-01T00:00:00Z',
                        },
                    ]
                  : cursor == 'albums-page-2'
                  ? [
                      {
                        'count': 2,
                        'description': '',
                        'id': '00000000-0000-7000-8000-000000000021',
                        'role': 'owner',
                        'shared': false,
                        'title': 'Home album 20',
                        'updated_at': '2026-01-01T00:00:00Z',
                      },
                    ]
                  : [
                      {
                        'count': 2,
                        'description': '',
                        'id': '00000000-0000-7000-8000-000000000022',
                        'role': 'owner',
                        'shared': false,
                        'title': 'Home album 21',
                        'updated_at': '2026-01-01T00:00:00Z',
                      },
                    ],
              'next_cursor': cursor == null
                  ? 'albums-page-2'
                  : cursor == 'albums-page-2'
                  ? 'albums-page-3'
                  : null,
            }),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        if (request.url.path.endsWith('/assets')) {
          return http.Response(
            jsonEncode({'items': <Object>[], 'next_cursor': null}),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        return http.Response('', 404);
      });
      await _start(tester, fixture, client, libraryContentBuilder: _library);
      expect(find.text('Library for Alex'), findsOneWidget);

      final libraryScroll = find.byType(Scrollable).first;
      await tester.drag(libraryScroll, const Offset(0, -900));
      await tester.pumpAndSettle();
      final libraryOffset = tester
          .state<ScrollableState>(libraryScroll)
          .position
          .pixels;
      expect(libraryOffset, greaterThan(300));

      await _selectDestination(tester, 'Albums');
      expect(find.text('Load albums'), findsOneWidget);
      await tester.tap(find.text('Load albums'));
      await tester.pumpAndSettle();
      expect(find.text('Home album 0'), findsOneWidget);
      final lastAlbum = find.text('Home album 19');
      expect(lastAlbum, findsOneWidget);
      expect(requests, hasLength(1));
      expect(requests.single.url.host, 'home.example.org');
      expect(requests.single.url.path, '/api/photos/v1/albums');
      expect(requests.single.url.queryParameters['filter'], 'owned');
      expect(requests.single.headers['authorization'], 'Bearer $accessToken');
      final albumScroll = find.descendant(
        of: find.byKey(const ValueKey('owner-albums-scroll')),
        matching: find.byType(Scrollable),
      );
      await tester.ensureVisible(find.text('Load more albums'));
      await tester.tap(find.text('Load more albums'));
      await tester.pumpAndSettle();
      expect(find.text('Home album 20'), findsOneWidget);
      expect(
        requests.where((request) => request.url.path.endsWith('/albums')),
        hasLength(2),
      );
      await tester.ensureVisible(lastAlbum);
      await tester.pumpAndSettle();
      final albumsOffset = tester
          .state<ScrollableState>(albumScroll)
          .position
          .pixels;
      expect(albumsOffset, greaterThan(0));
      final albumTile = find.ancestor(
        of: lastAlbum,
        matching: find.byType(InkWell),
      );
      final tile = tester.widget<InkWell>(albumTile);
      expect(tile.canRequestFocus, isTrue);
      expect(tile.onTap, isNotNull);

      await _selectDestination(tester, 'Library');
      await _selectDestination(tester, 'Albums');
      expect(find.text('Home album 20'), findsOneWidget);
      expect(
        tester.state<ScrollableState>(albumScroll).position.pixels,
        albumsOffset,
      );
      expect(
        requests.where((request) => request.url.path.endsWith('/albums')),
        hasLength(2),
      );

      final firstAlbum = find.text('Home album 0');
      await tester.ensureVisible(firstAlbum);
      await tester.tap(firstAlbum);
      await tester.pumpAndSettle();
      expect(find.text('No photos in this album'), findsOneWidget);
      expect(
        requests.where((request) => request.url.path.endsWith('/assets')),
        hasLength(1),
      );
      await _selectDestination(tester, 'Library');
      expect(
        find.text('No photos in this album', skipOffstage: false),
        findsOneWidget,
      );
      expect(
        tester
            .widget<TickerMode>(
              find.byKey(
                const ValueKey('photos-destination-ticker-1'),
                skipOffstage: false,
              ),
            )
            .enabled,
        isFalse,
      );
      expect(
        tester
            .widget<ExcludeFocus>(
              find.byKey(
                const ValueKey('photos-destination-focus-1'),
                skipOffstage: false,
              ),
            )
            .excluding,
        isTrue,
      );
      expect(
        tester
            .widget<ExcludeSemantics>(
              find.byKey(
                const ValueKey('photos-destination-semantics-1'),
                skipOffstage: false,
              ),
            )
            .excluding,
        isTrue,
      );
      expect(
        tester
            .widget<IgnorePointer>(
              find.byKey(
                const ValueKey('photos-destination-pointer-1'),
                skipOffstage: false,
              ),
            )
            .ignoring,
        isTrue,
      );
      await _selectDestination(tester, 'Albums');
      expect(find.text('No photos in this album'), findsOneWidget);
      expect(
        requests.where((request) => request.url.path.endsWith('/assets')),
        hasLength(1),
      );
      await tester.tap(find.text('Back to Albums'));
      await tester.pumpAndSettle();
      expect(find.text('Home album 20'), findsOneWidget);
      await tester.ensureVisible(find.text('Load more albums'));
      await tester.tap(find.text('Load more albums'));
      await tester.pumpAndSettle();
      expect(find.text('Home album 21'), findsOneWidget);
      final albumRequests = requests
          .where((request) => request.url.path.endsWith('/albums'))
          .toList();
      expect(albumRequests, hasLength(3));
      expect(
        albumRequests.map((request) => request.url.queryParameters['cursor']),
        [null, 'albums-page-2', 'albums-page-3'],
      );

      await _selectDestination(tester, 'Library');
      final returnedScroll = find.descendant(
        of: find.byKey(const ValueKey('photos-library-scroll')),
        matching: find.byType(Scrollable),
      );
      expect(
        tester.state<ScrollableState>(returnedScroll).position.pixels,
        libraryOffset,
      );

      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      expect(find.text('Bea on $_secondServer'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(
        tester
            .state<ScrollableState>(
              find.descendant(
                of: find.byKey(const ValueKey('photos-library-scroll')),
                matching: find.byType(Scrollable),
              ),
            )
            .position
            .pixels,
        libraryOffset,
      );

      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Bea on $_secondServer'));
      await settle(
        tester,
        done: () => find.text('Library for Bea').evaluate().isNotEmpty,
      );
      expect(find.text('Library for Alex'), findsNothing);
      expect(find.text('Library for Bea'), findsOneWidget);
      expect(find.text('Home album 21'), findsNothing);
      expect(
        tester.state<ScrollableState>(find.byType(Scrollable)).position.pixels,
        0,
      );
      await _selectDestination(tester, 'Albums');
      expect(find.text('Load albums'), findsOneWidget);
      await tester.tap(find.text('Load albums'));
      await tester.pumpAndSettle();
      expect(
        requests.where((request) => request.url.host == 'second.example.org'),
        hasLength(1),
      );
      expect(requests.last.url.host, 'second.example.org');
      expect(requests.last.url.queryParameters['filter'], 'owned');
      semantics.dispose();
      expect(tester.takeException(), isNull);
      client.close();
    },
  );

  testWidgets('signed_in_library_account_menu_can_sign_out_last_account', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    final fixture = await _phone(tester);
    final client = MockClient((_) async => http.Response('{}', 404));
    await _start(
      tester,
      fixture,
      client,
      libraryContentBuilder: _library,
      sessions: [fixture.alex],
    );

    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(TextButton, 'Sign out'));
    await tester.pumpAndSettle();
    expect(find.text('Sign out of Photos?'), findsOneWidget);
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await settle(
      tester,
      done: () => find.text('Library for Alex').evaluate().isEmpty,
    );

    expect(find.byTooltip('Account'), findsNothing);
    client.close();
  });

  testWidgets('signed_in_library_announces_failed_account_switch_once', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    final semantics = tester.ensureSemantics();
    final fixture = await _phone(tester);
    final client = MockClient((_) async => http.Response('{}', 404));
    await _start(
      tester,
      fixture,
      client,
      libraryContentBuilder: _library,
      failRestoreAccount: fixture.bea.record.accountKey,
    );

    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Bea on $_secondServer'));
    await settle(
      tester,
      done: () => find
          .text("Couldn't recheck this account. It wasn't switched.")
          .evaluate()
          .isNotEmpty,
    );
    final notice = find.text(
      "Couldn't recheck this account. It wasn't switched.",
    );
    expect(notice, findsOneWidget);
    expect(tester.getSemantics(notice).flagsCollection.isLiveRegion, isTrue);
    expect(find.text('Library for Alex'), findsOneWidget);
    expect(find.text('Library for Bea'), findsNothing);

    semantics.dispose();
    client.close();
  });

  testWidgets(
    'hidden_album_auth_expiry_dismisses_picker_and_rejects_stale_choice',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final albumResponse = Completer<http.Response>();
      final albumStarted = Completer<void>();
      final client = MockClient((request) async {
        if (request.url.path == '/api/photos/v1/albums') {
          albumStarted.complete();
          return albumResponse.future;
        }
        if (request.url.path == '/oauth/token') {
          return http.Response(
            jsonEncode({'error': 'invalid_grant'}),
            400,
            headers: {'content-type': 'application/json'},
          );
        }
        return http.Response('{}', 404);
      });
      final fixture = await _phone(tester, tokenClient: client);
      late _Sessions appSessions;
      await _start(
        tester,
        fixture,
        client,
        libraryContentBuilder: _library,
        onSessions: (sessions) => appSessions = sessions,
      );

      await _selectDestination(tester, 'Albums');
      await tester.tap(find.text('Load albums'));
      await tester.pump();
      expect(albumStarted.isCompleted, isTrue);
      await _selectDestination(tester, 'Library');
      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      final choice = tester.widget<ListTile>(
        find.ancestor(
          of: find.text('Bea on $_secondServer'),
          matching: find.byType(ListTile),
        ),
      );
      final staleChoice = choice.onTap!;

      albumResponse.complete(
        http.Response(
          jsonEncode({
            'type': 'urn:stube:problem:unauthenticated',
            'title': 'Sign in required',
            'status': 401,
          }),
          401,
          headers: {'content-type': 'application/problem+json'},
        ),
      );
      await settle(
        tester,
        done: () => find.textContaining('Signed out').evaluate().isNotEmpty,
      );

      expect(appSessions.signOutCalls, 1);
      expect(find.text('Bea on $_secondServer'), findsNothing);
      expect(find.textContaining('Signed out'), findsOneWidget);
      staleChoice();
      await tester.pumpAndSettle();
      expect(appSessions.signOutCalls, 1);
      expect(find.textContaining('Signed out'), findsOneWidget);
      expect(find.byType(PhotosLibraryNavigation), findsNothing);
      expect(tester.takeException(), isNull);
      client.close();
    },
  );
}

Future<_AppFixture> _phone(
  WidgetTester tester, {
  http.Client? tokenClient,
}) async {
  final phone = (await tester.runAsync(Phone.create))!;
  addTearDown(phone.dispose);
  final accounts = await tester.runAsync(() async {
    final second = serverAt(_secondServer, name: 'Second server');
    final servers = [serverAt(home, name: 'Home server'), second];
    final sessionManager = tokenClient == null
        ? phone.sessions()
        : AccountSessions(
            base: phone.accounts,
            secrets: phone.secrets,
            hooks: const AccountSignOutHooks.none(),
            httpClient: tokenClient,
          );
    await phone.accounts.create(recursive: true);
    await FileServerStorage(File('${phone.root.path}/servers.json'))
        .save(servers);
    final alexResult = await sessionManager.adopt(servers.first, signedIn());
    final alex = (alexResult as SessionAdopted).session;
    final beaResult = await sessionManager.adopt(
      second,
      signedIn(
        account: 'stube:identity:account:bea',
        name: 'Bea',
        refresh: 'refresh-bea',
        sid: 'session-bea',
      ),
    );
    phone.accountsSelectionFile.writeAsStringSync(
      jsonEncode({'account': alex.record.accountKey, 'pendingServer': null}),
    );
    return [alex, (beaResult as SessionAdopted).session];
  });
  return _AppFixture(phone, accounts![0], accounts[1]);
}

Future<void> _start(
  WidgetTester tester,
  _AppFixture fixture,
  http.Client client, {
  Widget Function(AccountSession session)? libraryContentBuilder,
  List<AccountSession>? sessions,
  String? failRestoreAccount,
  void Function(_Sessions sessions)? onSessions,
}) async {
  await tester.pumpWidget(
    StubeApp(
      httpClient: client,
      openStorage: fixture.phone.open,
      secrets: fixture.phone.secrets,
      createSessions: (base) {
        final created = _Sessions(
          base,
          fixture.phone.secrets,
          sessions ?? [fixture.alex, fixture.bea],
        )..failRestoreAccount = failRestoreAccount;
        onSessions?.call(created);
        return created;
      },
      libraryContentBuilder: libraryContentBuilder,
    ),
  );
  await settle(
    tester,
    done: () =>
        find.text('Signed in as Alex').evaluate().isNotEmpty ||
        find.text('Library for Alex').evaluate().isNotEmpty,
  );
}

Widget _library(AccountSession session) => ListView.builder(
  key: const ValueKey<String>('photos-library-scroll'),
  itemCount: 80,
  itemBuilder: (_, index) => SizedBox(
    height: 80,
    child: Center(
      child: Text(
        index == 0
            ? 'Library for ${session.record.name}'
            : '${session.record.name} photo $index',
      ),
    ),
  ),
);

Future<void> _selectDestination(WidgetTester tester, String label) async {
  await tester.tap(
    find.descendant(of: find.byType(NavigationBar), matching: find.text(label)),
  );
  await tester.pumpAndSettle();
}

void _size(WidgetTester tester) {
  tester.view.physicalSize = const Size(390, 844);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
}
