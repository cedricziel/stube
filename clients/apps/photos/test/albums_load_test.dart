import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/app_fixture.dart';

/// Pages of album titles by filter, and every list request as `filter` or `filter@cursor`.
class _Server {
  final pages = <String, List<List<String>>>{
    'owned': [
      ['Family'],
    ],
    'shared': [
      ['Hillside'],
    ],
  };
  final asked = <String>[];
  Completer<void>? gate;
  bool fails = false;
  bool signedOut = false;

  late final http.Client client = MockClient((request) async {
    if (request.url.path != '/api/photos/v1/albums') {
      return _json({'items': <Object>[], 'next_cursor': null});
    }
    final filter = request.url.queryParameters['filter']!;
    final cursor = request.url.queryParameters['cursor'];
    asked.add(cursor == null ? filter : '$filter@$cursor');
    await gate?.future;
    if (signedOut) {
      return http.Response(
        jsonEncode({
          'type': 'urn:stube:problem:unauthenticated',
          'title': 'Sign in required',
          'status': 401,
        }),
        401,
        headers: {'content-type': 'application/problem+json'},
      );
    }
    if (fails) {
      return http.Response(
        jsonEncode({
          'type': 'urn:stube:problem:unavailable',
          'title': 'The server is busy',
          'status': 503,
        }),
        503,
        headers: {'content-type': 'application/problem+json'},
      );
    }
    final index = int.parse(cursor ?? '0');
    return _json({
      'items': [
        for (final title in pages[filter]![index])
          {
            'count': 1,
            'description': '',
            'id': 'album-$title',
            'role': filter == 'owned' ? 'owner' : 'viewer',
            'shared': filter == 'shared',
            'title': title,
            'updated_at': '2026-01-01T00:00:00Z',
          },
      ],
      'next_cursor': index + 1 < pages[filter]!.length ? '${index + 1}' : null,
    });
  });

  static http.Response _json(Object body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );
}

void main() {
  late Directory locks;
  late _Server server;
  late bool active;
  late int ended;
  late int signInsOffered;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('albums-load');
    server = _Server();
    active = true;
    ended = signInsOffered = 0;
  });

  tearDown(() async {
    server.client.close();
    await locks.delete(recursive: true);
  });

  Future<void> start(WidgetTester tester, {bool revoked = false}) async {
    final session = await albumSession(
      tester,
      accountId: subject,
      locks: locks,
      revoked: revoked,
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: SignedInScreen(
          session: session,
          httpClient: NoNewCounts(server.client),
          isSessionActive: (AccountSession _) => active,
          onAuthenticationFailure: (_) async => ended++,
          onReauthenticate: (_) => signInsOffered++,
          libraryContentBuilder: (_) => const Text('The library'),
        ),
      ),
    );
    await settle(tester);
  }

  Future<void> open(WidgetTester tester, String tab) async {
    await tester.tap(find.bySemanticsLabel(RegExp('^$tab\nTab ')));
    await tester.pump();
  }

  Future<void> resume(WidgetTester tester) async {
    for (final state in const [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.paused,
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    await tester.pump();
  }

  testWidgets('albums_load_when_their_tab_opens', (tester) async {
    await start(tester);
    await resume(tester);
    expect(server.asked, isEmpty);

    server.gate = Completer();
    await open(tester, 'Albums');
    expect(find.text('Loading albums'), findsOneWidget);
    server.gate!.complete();
    await settle(tester);
    expect(find.text('Family'), findsOneWidget);
    expect(server.asked, ['owned']);
  });

  testWidgets('coming_back_shows_new_albums_and_keeps_the_list_meanwhile', (
    tester,
  ) async {
    await start(tester);
    await open(tester, 'Albums');
    await settle(tester);

    for (final (title, comeBack) in [
      (
        'Phone album',
        () async {
          await open(tester, 'Library');
          await open(tester, 'Albums');
        },
      ),
      ('Second phone album', () => resume(tester)),
    ]) {
      server.pages['owned']!.single.add(title);
      server.gate = Completer();
      await comeBack();
      await tester.pump();
      expect(find.text('Family'), findsOneWidget);
      expect(find.byType(StubeLoading), findsNothing);
      expect(find.text(title), findsNothing);
      server.gate!.complete();
      await settleOrFail(
        tester,
        done: () => find.text(title).evaluate().isNotEmpty,
        what: title,
      );
    }
    expect(server.asked, ['owned', 'owned', 'owned']);

    await open(tester, 'Library');
    await resume(tester);
    expect(server.asked, hasLength(3), reason: 'the list is not on screen');
  });

  testWidgets('coming_back_refreshes_what_is_shared_when_that_is_chosen', (
    tester,
  ) async {
    await start(tester);
    await open(tester, 'Albums');
    await settle(tester);
    await tester.tap(find.text('Shared with me'));
    await settle(tester);

    server.pages['shared'] = [[]];
    await open(tester, 'Library');
    await open(tester, 'Albums');
    await settleOrFail(
      tester,
      done: () => find.text('Hillside').evaluate().isEmpty,
      what: 'the album that is no longer shared to go',
    );
    expect(server.asked, ['owned', 'shared', 'shared']);
  });

  testWidgets('coming_back_keeps_the_pages_that_were_loaded', (tester) async {
    server.pages['owned'] = [
      ['Family'],
      ['Garden'],
      ['Boat'],
    ];
    await start(tester);
    await open(tester, 'Albums');
    await settle(tester);
    await tester.ensureVisible(find.text('Load more albums'));
    await tester.pump();
    await tester.tap(find.text('Load more albums'));
    await settle(tester);

    server.pages['owned']![1] = ['Garden party'];
    await open(tester, 'Library');
    await open(tester, 'Albums');
    await settleOrFail(
      tester,
      done: () => find.text('Garden party').evaluate().isNotEmpty,
      what: 'the renamed album',
    );
    expect(find.text('Family'), findsOneWidget);
    expect(find.text('Boat'), findsNothing);
    expect(server.asked, ['owned', 'owned@1', 'owned', 'owned@1']);
    await tester.ensureVisible(find.text('Load more albums'));
    await tester.pump();
    await tester.tap(find.text('Load more albums'));
    await settle(tester);
    expect(find.text('Boat'), findsOneWidget);
  });

  testWidgets(
    'an_open_album_stays_open_and_its_list_is_fresh_on_the_way_back',
    (tester) async {
      await start(tester);
      await open(tester, 'Albums');
      await settle(tester);
      await tester.ensureVisible(find.text('Family'));
      await tester.pump();
      await tester.tap(find.text('Family'));
      await settle(tester);

      server.pages['owned']!.single.add('Phone album');
      await resume(tester);
      expect(find.byTooltip('Back to Albums'), findsOneWidget);
      expect(server.asked, ['owned']);

      await tester.tap(find.byTooltip('Back to Albums'));
      await tester.pump();
      expect(find.text('Family'), findsOneWidget);
      await settleOrFail(
        tester,
        done: () => find.text('Phone album').evaluate().isNotEmpty,
        what: 'the new album',
      );
      expect(server.asked, ['owned', 'owned']);
    },
  );

  testWidgets('an_account_that_is_no_longer_current_asks_for_nothing', (
    tester,
  ) async {
    await start(tester);
    active = false;
    await open(tester, 'Albums');
    await tester.pump();
    expect(server.asked, isEmpty);

    active = true;
    await open(tester, 'Library');
    await open(tester, 'Albums');
    await settle(tester);
    active = false;
    await resume(tester);
    expect(server.asked, ['owned']);
  });

  testWidgets('loading_by_itself_never_signs_the_person_out', (tester) async {
    server.signedOut = true;
    await start(tester, revoked: true);
    await open(tester, 'Albums');
    await settle(tester);
    expect(find.text('Sign in again to view your albums.'), findsOneWidget);
    await resume(tester);
    await settle(tester);
    expect(ended, 0);

    await tester.tap(find.text('Sign in again'));
    expect(signInsOffered, 1);

    // What the person asks for still ends the session.
    await tester.tap(find.text('Shared with me'));
    await settle(tester);
    expect(ended, greaterThan(0));
  });

  testWidgets('a_failure_says_what_happened_and_can_be_tried_again', (
    tester,
  ) async {
    server.fails = true;
    await start(tester);
    await open(tester, 'Albums');
    await settle(tester);
    expect(find.text('The server is busy'), findsOneWidget);

    server.fails = false;
    await tester.tap(find.text('Retry'));
    await settle(tester);
    expect(find.text('Family'), findsOneWidget);

    server.fails = true;
    await resume(tester);
    await settleOrFail(
      tester,
      done: () => find.text('The server is busy').evaluate().isNotEmpty,
      what: 'the failed refresh',
    );
    expect(find.text('Family'), findsOneWidget);

    server.fails = false;
    await open(tester, 'Library');
    await open(tester, 'Albums');
    await settleOrFail(
      tester,
      done: () => find.text('The server is busy').evaluate().isEmpty,
      what: 'the refresh that worked',
    );
    expect(find.text('Family'), findsOneWidget);
  });

  testWidgets('the_filter_starts_where_the_albums_do', (tester) async {
    // Enough albums to have a filter.
    server.pages['owned']!.single.addAll([
      for (var i = 1; i < 12; i++) 'Garden $i',
    ]);
    await start(tester);
    await open(tester, 'Albums');
    await settle(tester);

    expect(
      tester.getRect(find.byType(StubeFilterField)).left,
      tester.getRect(find.byType(PhotosAlbumCover).first).left,
    );
  });
}
