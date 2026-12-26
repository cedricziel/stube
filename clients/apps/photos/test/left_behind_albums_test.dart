import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/app_fixture.dart';

const _summer = '11111111-1111-7111-8111-111111111111';
const _birthday = '22222222-2222-7222-8222-222222222222';
const _leftBehind = '/api/photos/v1/albums/left-behind';
const _formerMembers = '/api/v1/household/former-members';

/// The routes the Albums tab asks. [status] is the answer to the left-behind list.
class _Server {
  int status = 200;
  int deleteStatus = 204;

  /// The answer to who left; it names Sam only.
  int namesStatus = 200;
  Completer<void>? deleting;
  final requests = <http.Request>[];
  final albums = <Map<String, Object?>>[
    _album(_summer, 'Summer', people: 2, by: 'stube:core:account:sam'),
    _album(_birthday, 'Birthday'),
  ];

  static Map<String, Object?> _album(
    String id,
    String title, {
    int? people,
    String by = 'stube:core:account:left',
  }) => {
    'id': 'stube:photos:album:$id',
    'title': title,
    'left_by': by,
    'everyone_in_household': people == null,
    'people': people,
  };

  List<http.Request> get lists => [
    for (final request in requests)
      if (request.method == 'GET' && request.url.path == _leftBehind) request,
  ];

  List<http.Request> get deletes => [
    for (final request in requests)
      if (request.method == 'DELETE') request,
  ];

  late final http.Client client = MockClient((request) async {
    requests.add(request);
    final path = request.url.path;
    if (request.method == 'DELETE') {
      await deleting?.future;
      if (deleteStatus != 204) return _problem(deleteStatus);
      albums.removeWhere(
        (album) => path == '$_leftBehind/${'${album['id']}'.split(':').last}',
      );
      return http.Response('', 204);
    }
    if (path == _leftBehind) {
      if (status != 200) return _problem(status);
      // One album a page: a page may be short and still have a next one.
      final index = int.parse(request.url.queryParameters['cursor'] ?? '0');
      return _json({
        'items': [if (index < albums.length) albums[index]],
        'next_cursor': index + 1 < albums.length ? '${index + 1}' : null,
      });
    }
    if (path == _formerMembers) {
      if (namesStatus != 200) return _problem(namesStatus);
      return _json({
        'items': [
          {'id': 'stube:core:account:sam', 'display_name': 'Sam'},
        ],
        'next_cursor': null,
      });
    }
    return _json({
      'items': [
        if (path == '/api/photos/v1/albums')
          // Enough albums to have a filter.
          for (final title in [
            'Family',
            'Garden',
            for (var i = 2; i < 12; i++) 'Album $i',
          ])
            {
              'count': 1,
              'description': '',
              'id': 'album-$title',
              'role': 'owner',
              'shared': false,
              'title': title,
              'updated_at': '2026-01-01T00:00:00Z',
            },
      ],
      'next_cursor': null,
    });
  });

  static http.Response _json(Object body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );

  static http.Response _problem(int status) => http.Response(
    jsonEncode({
      'type': 'urn:stube:problem:test',
      'title': 'Not now',
      'status': status,
    }),
    status,
    headers: {'content-type': 'application/problem+json'},
  );
}

void main() {
  late Directory locks;
  late _Server server;
  late int ended;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('left-behind');
    server = _Server();
    ended = 0;
  });

  tearDown(() async {
    server.client.close();
    await locks.delete(recursive: true);
  });

  Future<void> start(WidgetTester tester) async {
    final session = await albumSession(
      tester,
      accountId: subject,
      locks: locks,
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: SignedInScreen(
          session: session,
          httpClient: server.client,
          isSessionActive: (AccountSession _) => true,
          onAuthenticationFailure: (_) async => ended++,
          onReauthenticate: (_) {},
          libraryContentBuilder: (_) => const Text('The library'),
        ),
      ),
    );
    await settle(tester);
  }

  Future<void> open(WidgetTester tester, String tab) async {
    await tester.tap(find.bySemanticsLabel(RegExp('^$tab\nTab ')));
    await settle(tester);
  }

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.ensureVisible(finder);
    await tester.pump();
    await tester.tap(finder);
    await settle(tester);
  }

  final entry = find.textContaining('Albums left behind');
  Finder deleteSummer() => find.bySemanticsLabel('Delete: Summer');

  Future<void> openPage(WidgetTester tester) async {
    await start(tester);
    await open(tester, 'Albums');
    await tap(tester, entry);
  }

  testWidgets('a_household_owner_sees_the_albums_left_behind', (tester) async {
    await start(tester);
    expect(server.lists, isEmpty, reason: 'the tab was never opened');

    await open(tester, 'Albums');
    expect(find.text('Albums left behind (2)'), findsOneWidget);
    expect(
      tester.getTopLeft(entry).dy,
      greaterThan(tester.getTopLeft(find.text('Garden')).dy),
    );

    await tap(tester, entry);
    expect(find.text('Summer'), findsOneWidget);
    expect(find.text('Sam · 2 people see it'), findsOneWidget);
    expect(find.text('Birthday'), findsOneWidget);
    expect(
      find.text('Someone who left · Everyone in the household sees it'),
      findsOneWidget,
    );
    expect(find.text('Family'), findsNothing);

    await tap(tester, find.byTooltip('Back to Albums'));
    expect(find.text('Family'), findsOneWidget);
    expect(entry, findsOneWidget);
  });

  testWidgets('a_name_that_cannot_be_read_leaves_the_list_as_it_was', (
    tester,
  ) async {
    server.namesStatus = 503;
    await openPage(tester);
    expect(find.text('Someone who left · 2 people see it'), findsOneWidget);
    expect(find.text('Not now'), findsNothing);
  });

  testWidgets('nobody_else_sees_an_entry', (tester) async {
    await start(tester);
    for (final (status, albums) in [
      (403, true),
      (401, true),
      (500, true),
      (200, false),
    ]) {
      server.status = status;
      if (!albums) server.albums.clear();
      await open(tester, 'Library');
      await open(tester, 'Albums');
      expect(server.lists, isNotEmpty);
      expect(
        server.requests.where((r) => r.url.path == _formerMembers),
        isEmpty,
      );
      server.requests.clear();
      expect(find.text('Family'), findsOneWidget);
      expect(entry, findsNothing, reason: '$status');
      expect(find.text('Not now'), findsNothing);
    }
    expect(ended, 0, reason: 'nobody asked for this list');
  });

  testWidgets('the_entry_stays_out_of_shared_with_me_and_a_filtered_list', (
    tester,
  ) async {
    await start(tester);
    await open(tester, 'Albums');
    await tester.enterText(find.byType(TextField), 'gar');
    await settle(tester);
    expect(find.text('Garden'), findsOneWidget);
    expect(entry, findsNothing);

    await tap(tester, find.text('Shared with me'));
    expect(entry, findsNothing);
  });

  testWidgets('delete_asks_first_and_ends_one_album', (tester) async {
    await openPage(tester);

    await tap(tester, deleteSummer());
    expect(
      find.text(
        'Delete “Summer”? The album ends for everyone who sees it. No photo '
        'is deleted.',
      ),
      findsOneWidget,
    );
    await tap(tester, find.text('Cancel'));
    expect(server.deletes, isEmpty);
    expect(find.text('Summer'), findsOneWidget);

    await tap(tester, deleteSummer());
    await tap(tester, find.text('Delete album'));
    expect(server.deletes.single.url.path, '$_leftBehind/$_summer');
    expect(server.deletes.single.headers['idempotency-key'], isNotEmpty);
    expect(find.text('Summer'), findsNothing);
    expect(find.text('“Summer” is deleted.'), findsOneWidget);
    expect(find.text('Birthday'), findsOneWidget);

    await tap(tester, find.byTooltip('Back to Albums'));
    expect(find.text('Albums left behind (1)'), findsOneWidget);
  });

  testWidgets('a_refused_delete_keeps_the_album_and_one_gone_already_goes', (
    tester,
  ) async {
    await openPage(tester);

    server.deleteStatus = 503;
    await tap(tester, deleteSummer());
    await tap(tester, find.text('Delete album'));
    expect(find.text('Not now'), findsOneWidget);
    expect(find.text('Summer'), findsOneWidget);

    server.deleteStatus = 404;
    await tap(tester, find.text('Delete album'));
    expect(find.text('Summer'), findsNothing);
  });

  testWidgets('deleting_the_last_one_leaves_no_entry', (tester) async {
    server.albums.removeLast();
    await openPage(tester);

    await tap(tester, deleteSummer());
    await tap(tester, find.text('Delete album'));
    expect(find.text('No albums left behind'), findsOneWidget);

    await tap(tester, find.byTooltip('Back to Albums'));
    expect(find.text('Family'), findsOneWidget);
    expect(entry, findsNothing);
  });

  testWidgets('escape_closes_the_question_before_the_page', (tester) async {
    await openPage(tester);

    await tap(tester, deleteSummer());
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    expect(find.text('Delete album'), findsNothing);
    expect(find.text('Summer'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    expect(find.text('Family'), findsOneWidget);
  });

  testWidgets('coming_back_while_a_delete_runs_does_not_bring_it_back', (
    tester,
  ) async {
    await openPage(tester);
    server.deleting = Completer();
    await tap(tester, deleteSummer());
    await tap(tester, find.text('Delete album'));

    await open(tester, 'Library');
    await open(tester, 'Albums');
    server.deleting!.complete();
    await settle(tester);
    expect(find.text('Summer'), findsNothing);
    expect(find.text('Birthday'), findsOneWidget);
  });
}
