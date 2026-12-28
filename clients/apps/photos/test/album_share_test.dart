import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/app_fixture.dart';

const _album = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
const _alex = 'stube:core:account:00000000-0000-7000-8000-00000000000a';
const _bea = 'stube:core:account:00000000-0000-7000-8000-00000000000b';
const _guest = 'stube:core:account:00000000-0000-7000-8000-00000000000c';
const _household = 'stube:core:household:00000000-0000-7000-8000-0000000000ff';

/// The server as Alex sees it, who owns one album in a household with Bea and a guest.
class _Home {
  /// Who the album is shared with.
  List<String> subjects = [];

  /// Photos Alex sees and the others do not; the server says it only once the album is shared.
  int? notShown = 1;

  bool sharingFails = false;
  bool readingFails = false;
  final sent = <Object?>[];

  late final http.Client client = MockClient((request) async {
    final path = request.url.path;
    if (request.method == 'POST' && path == '/api/v1/shares') {
      final body = jsonDecode(request.body) as Map<String, dynamic>;
      sent.add(body);
      if (sharingFails) return _problem('That did not work', 503);
      subjects = [...subjects, body['subject'] as String];
      return _json(_share(body['subject'] as String), status: 201);
    }
    if (request.method == 'DELETE') {
      sent.add(path);
      subjects = [
        for (final subject in subjects)
          if (!path.endsWith(subject.split(':').last)) subject,
      ];
      return http.Response('', 204);
    }
    if (request.method != 'GET') return _problem('Not expected', 405);
    if (path == '/api/v1/household/members') {
      return _page([
        {
          'id': _alex,
          'username': 'alex',
          'display_name': 'Alex',
          'email': null,
          'role': 'owner',
        },
        {
          'id': _bea,
          'username': 'bea',
          'display_name': 'Bea',
          'email': null,
          'role': 'member',
        },
        {
          'id': _guest,
          'username': 'gil',
          'display_name': 'Gil',
          'email': null,
          'role': 'guest',
        },
      ]);
    }
    if (path == '/api/v1/shares') {
      if (readingFails) return _problem('Not now', 503);
      return _page([for (final subject in subjects) _share(subject)]);
    }
    if (path == '/api/photos/v1/albums') {
      return _page([
        {..._summary, 'count': 3, 'shared': subjects.isNotEmpty},
      ]);
    }
    if (path.endsWith('/assets')) return _page([]);
    return _json({
      ..._summary,
      'revision': 1,
      'sort': 'taken_desc',
      'created_at': '2026-01-01T00:00:00Z',
      if (subjects.isNotEmpty) 'not_shown_to_others': notShown,
    });
  });

  static const _summary = {
    'description': '',
    'id': _album,
    'owner': _alex,
    'role': 'owner',
    'title': 'Hillside',
    'updated_at': '2026-01-01T00:00:00Z',
  };

  static Map<String, Object?> _share(String subject) => {
    'id': 'stube:core:share:${subject.split(':').last}',
    'object': {
      'id': _album,
      'type': 'photos/album',
      'title': 'Hillside',
      'icon': 'album',
      'updated_at': '2026-01-01T00:00:00Z',
      'deep_link': '/photos/albums/x',
    },
    'subject': subject,
    if (subject == _household) 'audience': 'members',
    'role': 'viewer',
    'created_at': '2026-01-01T00:00:00Z',
  };

  static http.Response _json(Object body, {int status = 200}) => http.Response(
    jsonEncode(body),
    status,
    headers: {'content-type': 'application/json'},
  );

  static http.Response _page(List<Object> items) =>
      _json({'items': items, 'next_cursor': null});

  static http.Response _problem(String title, int status) => http.Response(
    jsonEncode({
      'type': 'urn:stube:problem:unavailable',
      'title': title,
      'status': status,
    }),
    status,
    headers: {'content-type': 'application/problem+json'},
  );
}

void main() {
  late Directory locks;
  late _Home home;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('album-share');
    home = _Home();
  });

  tearDown(() async {
    home.client.close();
    await locks.delete(recursive: true);
  });

  Future<void> tap(WidgetTester tester, Finder target) async {
    await tester.ensureVisible(target);
    await tester.pump();
    await tester.tap(target);
    await tester.pump();
    await settle(tester);
  }

  Future<void> openAlbum(WidgetTester tester) async {
    final session = await albumSession(
      tester,
      accountId: _alex,
      locks: locks,
      household: _household,
    );
    OwnerAlbumsSection section() => OwnerAlbumsSection(
      session: session,
      httpClient: home.client,
      isSessionActive: (_) => true,
      onAuthenticationFailure: (_) async {},
      retryDeadline: (_) => null,
      onRetryAfter: (_, _) {},
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(body: SingleChildScrollView(child: section())),
      ),
    );
    await settle(tester);
    await tap(tester, find.text('Hillside'));
  }

  Future<void> openSharing(WidgetTester tester) async {
    await openAlbum(tester);
    await tap(tester, find.byTooltip('Share album Hillside'));
  }

  Finder action(String action, String name) => find.descendant(
    of: find.widgetWithText(ListTile, name),
    matching: find.text(action),
  );

  testWidgets('an_owner_is_offered_sharing', (tester) async {
    await openAlbum(tester);
    expect(find.byTooltip('Share album Hillside'), findsOneWidget);
  });

  testWidgets('people_are_offered_before_the_whole_household', (tester) async {
    await openSharing(tester);
    expect(
      tester.getTopLeft(action('Share', 'Bea')).dy,
      lessThan(
        tester.getTopLeft(action('Share', 'Everyone in the household')).dy,
      ),
    );
  });

  testWidgets('share_screen_says_how_many_photos_are_not_shown', (
    tester,
  ) async {
    home.subjects = [_bea];
    await openSharing(tester);
    expect(
      find.textContaining('1 photo is not shown to others'),
      findsOneWidget,
    );

    home.notShown = 4;
    await tap(tester, action('Share', 'Everyone in the household'));
    expect(
      find.textContaining('4 photos are not shown to others'),
      findsOneWidget,
    );

    home.notShown = 0;
    await tap(tester, action('Remove', 'Bea'));
    await tap(tester, find.widgetWithText(FilledButton, 'Stop sharing'));
    expect(find.text('Others see every photo in this album.'), findsOneWidget);
  });

  testWidgets('an_uncounted_library_claims_no_number', (tester) async {
    home
      ..subjects = [_bea]
      ..notShown = null;
    await openSharing(tester);
    expect(find.textContaining('may not see all of them'), findsOneWidget);
    expect(find.textContaining('not shown to others'), findsNothing);
  });

  testWidgets('a_member_gets_and_loses_access', (tester) async {
    await openSharing(tester);
    expect(find.text('Not shared with anyone at home'), findsOneWidget);
    expect(find.text('Alex'), findsNothing);
    expect(find.textContaining('not shown to others'), findsNothing);
    expect(find.text('Gil'), findsNothing);

    await tap(tester, action('Share', 'Bea'));
    expect(home.sent.single, {
      'object': _album,
      'subject': _bea,
      'role': 'viewer',
    });
    expect(find.text('Bea can see this album now.'), findsOneWidget);
    expect(
      find.textContaining('1 photo is not shown to others'),
      findsOneWidget,
    );
    expect(find.text('Not shared with anyone at home'), findsNothing);

    await tap(tester, action('Remove', 'Bea'));
    await tap(tester, find.widgetWithText(FilledButton, 'Stop sharing'));
    expect(home.sent.last, '/api/v1/shares/stube:core:share:${_id(_bea)}');
    expect(find.text('Not shared with anyone at home'), findsOneWidget);
    expect(action('Share', 'Bea'), findsOneWidget);
  });

  testWidgets('everyone_includes_people_who_join_later', (tester) async {
    await openSharing(tester);
    expect(
      find.text('Also people who join later. Guests cannot see it.'),
      findsOneWidget,
    );
    await tap(tester, action('Share', 'Everyone in the household'));
    expect(home.sent.single, {
      'object': _album,
      'subject': _household,
      'role': 'viewer',
      'audience': 'members',
    });
    expect(
      find.text('Also people who join later. Guests cannot see it.'),
      findsOneWidget,
    );
    expect(find.text('Share with'), findsNothing);
  });

  testWidgets('a_refused_share_leaves_the_list_as_it_was', (tester) async {
    home.sharingFails = true;
    await openSharing(tester);
    await tap(tester, action('Share', 'Bea'));
    expect(find.text('That did not work'), findsOneWidget);
    expect(find.text('Not shared with anyone at home'), findsOneWidget);
    expect(action('Share', 'Bea'), findsOneWidget);
  });

  testWidgets('unreadable_sharing_claims_nothing_and_can_be_retried', (
    tester,
  ) async {
    home.readingFails = true;
    await openSharing(tester);
    expect(find.text('Not now'), findsOneWidget);
    expect(find.text('Not shared with anyone at home'), findsNothing);

    home.readingFails = false;
    await tap(tester, find.text('Retry'));
    expect(find.text('Not shared with anyone at home'), findsOneWidget);

    await tap(tester, find.byTooltip('Back to album'));
    expect(find.byTooltip('Back to Albums'), findsOneWidget);
    expect(find.text('Not shared with anyone at home'), findsNothing);
  });
}

String _id(String global) => global.split(':').last;
