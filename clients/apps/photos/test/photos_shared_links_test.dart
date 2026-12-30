import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/app_fixture.dart';
import 'support/jpeg_fixtures.dart';

const _old = '11111111-1111-7111-8111-111111111111';
const _new = '22222222-2222-7222-8222-222222222222';

/// The routes the Albums tab and its Shared links page ask.
class _Server {
  bool offline = false;
  bool endFails = false;

  /// Photos the server no longer shows.
  final gone = <String>{};
  final links = <Map<String, Object?>>[
    _link('a', 'photos/asset', _old, created: '2026-01-01', password: true),
    _link('f', 'files/file', _old, created: '2026-03-01'),
    _link('b', 'photos/asset', _new, created: '2026-02-01'),
  ];
  final requests = <http.Request>[];

  static Map<String, Object?> _link(
    String id,
    String type,
    String asset, {
    required String created,
    bool password = false,
  }) => {
    'id': id,
    'object': {
      'id': 'stube:${type.replaceAll('/', ':')}:$asset',
      'type': type,
      'title': 'Photo',
      'deep_link': '/x',
      'icon': 'photos',
      'updated_at': '2026-01-01T00:00:00Z',
    },
    'role': 'viewer',
    'has_password': password,
    'expires_at': password ? '2030-01-02T12:00:00Z' : '2030-03-04T12:00:00Z',
    'created_at': '${created}T00:00:00Z',
  };

  static Map<String, Object?> _asset(String id) => {
    'account_state': {'archived': false, 'favourite': false, 'hidden': false},
    'camera': <String, Object?>{},
    'file_name': 'photo.jpg',
    'has_motion': false,
    'id': 'stube:photos:asset:$id',
    'kind': 'photo',
    'media_type': 'image/jpeg',
    'revision': 1,
    'size': 1,
    'sources': {'description': 'file', 'location': 'file', 'taken': 'file'},
    'state': 'ready',
    'taken_at': '2026-07-04T10:00:00Z',
    'taken_local': id == _old ? '2026-07-04T12:00:00' : '2026-08-05T12:00:00',
  };

  late final http.Client client = MockClient((request) async {
    requests.add(request);
    final path = request.url.path;
    if (path.contains('/share-links')) {
      if (offline) throw http.ClientException('offline');
      if (request.method == 'DELETE') {
        if (endFails) return _problem(500);
        links.removeWhere((link) => path.endsWith('/${link['id']}'));
        return http.Response('', 204);
      }
      return _json({'items': links, 'next_cursor': null});
    }
    if (path.contains('/thumbnail/')) {
      return http.Response.bytes(jpegBaseline420, 200);
    }
    if (path.startsWith('/api/photos/v1/assets/')) {
      final id = path.split('/').last;
      return gone.contains(id) ? _problem(404) : _json(_asset(id));
    }
    return _json({
      'items': [
        if (path == '/api/photos/v1/albums')
          for (final title in ['Family', 'Garden'])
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

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('shared-links');
    server = _Server();
  });

  tearDown(() async {
    server.client.close();
    await locks.delete(recursive: true);
  });

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.ensureVisible(finder);
    await tester.pump();
    await tester.tap(finder);
    await settle(tester);
  }

  Future<void> start(
    WidgetTester tester, {
    StubeLanguage language = StubeLanguage.english,
  }) async {
    final session = await albumSession(
      tester,
      accountId: subject,
      locks: locks,
    );
    await tester.pumpWidget(
      StubeLanguageScope(
        language: language,
        chosen: language,
        child: MaterialApp(
          theme: StubeTheme.light(),
          locale: language.locale,
          supportedLocales: const [Locale('en'), Locale('de')],
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          home: SignedInScreen(
            session: session,
            httpClient: server.client,
            isSessionActive: (AccountSession _) => true,
            onAuthenticationFailure: (_) async {},
            onReauthenticate: (_) {},
            libraryContentBuilder: (_) => const Text('The library'),
          ),
        ),
      ),
    );
    await settle(tester);
    await tap(tester, find.bySemanticsLabel(RegExp('^Alb(ums|en)\nTab ')));
  }

  final entry = find.textContaining('Shared links (');
  const oldDate = 'Saturday, July 4, 2026';
  const newDate = 'Wednesday, August 5, 2026';

  testWidgets('the_row_opens_the_links_newest_first_and_back_returns', (
    tester,
  ) async {
    await start(tester);
    expect(find.text('Shared links (2)'), findsOneWidget);
    expect(
      tester.getTopLeft(entry).dy,
      greaterThan(tester.getTopLeft(find.text('Garden')).dy),
    );

    await tap(tester, entry);
    expect(find.text('Garden'), findsNothing);
    expect(find.text('Expires Mar 4, 2030'), findsOneWidget);
    expect(find.text('Expires Jan 2, 2030 · Password'), findsOneWidget);
    expect(
      tester.getTopLeft(find.text('Expires Mar 4, 2030')).dy,
      lessThan(
        tester.getTopLeft(find.text('Expires Jan 2, 2030 · Password')).dy,
      ),
    );
    expect(find.bySemanticsLabel(newDate), findsOneWidget);
    expect(find.bySemanticsLabel(oldDate), findsOneWidget);
    expect(
      find.bySemanticsLabel('End link: photo of $oldDate'),
      findsOneWidget,
    );

    await tester.binding.handlePopRoute();
    await settle(tester);
    expect(find.text('Garden'), findsOneWidget);
    await tap(tester, entry);
    await tap(tester, find.byTooltip('Back to Albums'));
    expect(entry, findsOneWidget);
  });

  testWidgets('no_row_without_a_link_to_a_photo', (tester) async {
    server.links.removeWhere(
      (link) => (link['object']! as Map)['type'] == 'photos/asset',
    );
    await start(tester);
    expect(entry, findsNothing);
  });

  testWidgets('ending_the_last_link_leaves_an_empty_page_and_no_row', (
    tester,
  ) async {
    await start(tester);
    await tap(tester, entry);
    server.endFails = true;
    await tap(tester, find.text('End link').first);
    expect(find.text('The link could not be ended.'), findsOneWidget);
    expect(find.text('End link'), findsNWidgets(2));

    server.endFails = false;
    await tap(tester, find.text('End link').first);
    expect(find.text('Link ended'), findsOneWidget);
    await tap(tester, find.text('End link'));
    expect(find.text('No shared links'), findsOneWidget);
    await tap(tester, find.byTooltip('Back to Albums'));
    expect(find.text('Garden'), findsOneWidget);
    expect(entry, findsNothing);
  });

  testWidgets('a_page_without_a_connection_tries_again', (tester) async {
    await start(tester);
    server.offline = true;
    await tap(tester, entry);
    expect(find.textContaining('No connection'), findsOneWidget);
    expect(find.text('No shared links'), findsNothing);
    server.offline = false;
    await tap(tester, find.text('Try again'));
    expect(find.text('End link'), findsNWidgets(2));
  });

  testWidgets('a_photo_that_cannot_be_read_shows_the_photo_icon', (
    tester,
  ) async {
    server.gone.add(_new);
    await start(tester);
    await tap(tester, entry);
    expect(find.bySemanticsLabel(newDate), findsNothing);
    expect(find.bySemanticsLabel('Photo'), findsOneWidget);
    expect(find.bySemanticsLabel(oldDate), findsOneWidget);
    expect(
      server.requests.where(
        (request) => request.url.path.contains('$_new/thumbnail'),
      ),
      isEmpty,
    );
  });

  testWidgets('a_link_made_in_an_album_shows_on_the_way_back', (tester) async {
    final made = [...server.links];
    server.links.clear();
    await start(tester);
    await tap(tester, find.text('Family'));
    server.links.addAll(made);
    await tap(tester, find.byTooltip('Back to Albums'));
    expect(find.text('Shared links (2)'), findsOneWidget);
  });

  testWidgets('the_row_and_page_are_german', (tester) async {
    await start(tester, language: StubeLanguage.germanFormal);
    await tap(tester, find.text('Geteilte Links (2)'));
    expect(find.text('Geteilte Links'), findsOneWidget);
    expect(find.textContaining('Gültig bis'), findsNWidgets(2));
    expect(find.text('Link beenden'), findsNWidgets(2));
  });
}
