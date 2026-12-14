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

  @override
  Future<RestoreResult> restore(List<Server> servers) async =>
      RestoreResult(sessions: sessions);

  @override
  Future<RestoreResult> restoreAccount(
    String accountKey,
    List<Server> servers,
  ) async => RestoreResult(
    sessions: [
      for (final session in sessions)
        if (session.record.accountKey == accountKey) session,
    ],
  );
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
    'signed_in_library_uses_real_albums_picker_and_session_scoped_storage',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final semantics = tester.ensureSemantics();
      final fixture = await _phone(tester);
      final requests = <http.Request>[];
      final client = MockClient((request) async {
        requests.add(request);
        if (request.url.path == '/api/photos/v1/albums') {
          return http.Response(
            jsonEncode({
              'items': [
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
              ],
              'next_cursor': null,
            }),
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
      final albumScroll = find.byType(Scrollable).first;
      await tester.ensureVisible(lastAlbum);
      await tester.pumpAndSettle();
      expect(
        tester.state<ScrollableState>(albumScroll).position.pixels,
        greaterThan(0),
      );
      final albumTile = find.ancestor(
        of: lastAlbum,
        matching: find.byType(InkWell),
      );
      final tile = tester.widget<InkWell>(albumTile);
      expect(tile.canRequestFocus, isTrue);
      expect(tile.onTap, isNotNull);

      await _selectDestination(tester, 'Library');
      final returnedScroll = find.byType(Scrollable).first;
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
        tester.state<ScrollableState>(find.byType(Scrollable)).position.pixels,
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
      expect(
        tester.state<ScrollableState>(find.byType(Scrollable)).position.pixels,
        0,
      );
      await _selectDestination(tester, 'Albums');
      await tester.tap(find.text('Load albums'));
      await tester.pumpAndSettle();
      expect(requests, hasLength(2));
      expect(requests.last.url.host, 'second.example.org');
      expect(requests.last.url.queryParameters['filter'], 'owned');
      semantics.dispose();
      expect(tester.takeException(), isNull);
      client.close();
    },
  );
}

Future<_AppFixture> _phone(WidgetTester tester) async {
  final phone = (await tester.runAsync(Phone.create))!;
  addTearDown(phone.dispose);
  final accounts = await tester.runAsync(() async {
    final second = serverAt(_secondServer, name: 'Second server');
    final alex = (await phone.seed(
      servers: [
        serverAt(home, name: 'Home server'),
        second,
      ],
    ))!;
    final beaResult = await phone.sessions().adopt(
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
}) async {
  await tester.pumpWidget(
    StubeApp(
      httpClient: client,
      openStorage: fixture.phone.open,
      secrets: fixture.phone.secrets,
      createSessions: (base) =>
          _Sessions(base, fixture.phone.secrets, [fixture.alex, fixture.bea]),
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
