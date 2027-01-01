import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/src/people_page.dart';
import 'package:stube_photos/src/person_page.dart';
import 'package:stube_photos/src/photos_linked_person.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import '../../../packages/stube_ui/test/support/large_text.dart';
import 'support/album_session.dart';
import 'support/app_fixture.dart';
import 'support/bundled_font.dart';
import 'support/jpeg_fixtures.dart';

String _uuid(int n) =>
    '00000000-0000-7000-8000-${n.toString().padLeft(12, '0')}';

/// The routes that Albums and the pages of the people ask.
class _Server {
  /// The answer to the list of people, when it is not 200.
  int peopleStatus = 200;
  bool offline = false;

  /// The answer to the photos of a person, when it is not 200.
  int photosStatus = 200;

  /// The answers to the next names, 0 for a lost one and 1 for one that was saved and lost;
  /// then 200.
  final naming = <int>[];

  /// The same for the next corrections.
  final correcting = <int>[];

  /// Holds back the answers about one person until it completes.
  Completer<void>? reading;

  /// The photos of each person.
  final photos = {
    1: [9],
    2: [9, 10],
  };
  int perPage = 50;

  /// What the server says about faces; null for an older one.
  Map<String, Object?>? faces;
  String worker = 'ready';
  bool statusOffline = false;

  /// The answers to the next switches, as for [naming].
  final switching = <int>[];
  late List<Map<String, Object?>> people = [
    _person(1, null),
    _person(2, 'Ben'),
  ];
  final requests = <http.Request>[];

  static Map<String, Object?> _person(
    int n,
    String? name, {
    int revision = 1,
  }) => {
    'id': 'stube:photos:person:${_uuid(n)}',
    'name': name,
    'hidden': false,
    'revision': revision,
    'cover': {
      'face': 'stube:photos:face:${_uuid(n)}',
      'asset': 'stube:photos:asset:${_uuid(n)}',
      'box': {'x': 0.1, 'y': 0.1, 'width': 0.2, 'height': 0.2},
    },
  };

  Iterable<http.Request> where(String method, String part) => requests.where(
    (request) => request.method == method && request.url.path.contains(part),
  );

  late final http.Client client = MockClient((request) async {
    requests.add(request);
    final url = request.url;
    final path = url.path;
    if (path.startsWith('/api/photos/v1/assets/') && path.endsWith('/faces')) {
      return _json({
        'items': [
          {
            'id': 'stube:photos:face:${_uuid(1)}',
            'box': {'x': 0.1, 'y': 0.1, 'width': 0.5, 'height': 0.5},
            'person': {'id': people.first['id'], 'name': people.first['name']},
          },
        ],
      });
    }
    if (path.contains('/thumbnail')) {
      return http.Response.bytes(jpegBaseline420, 200);
    }
    if (path == '/api/photos/v1/persons') {
      if (offline) throw http.ClientException('offline');
      if (peopleStatus != 200) return _problem(peopleStatus);
      final limit = int.parse(url.queryParameters['limit'] ?? '$perPage');
      final from = int.parse(url.queryParameters['cursor'] ?? '0');
      final to = from + limit;
      return _json({
        'items': people.skip(from).take(limit).toList(),
        'next_cursor': to < people.length ? '$to' : null,
      });
    }
    if (path.startsWith('/api/photos/v1/persons/')) {
      final at = people.indexWhere(
        (person) => '${person['id']}'.endsWith(path.split('/').last),
      );
      if (path.endsWith('/remove') || path.endsWith('/merge')) {
        return _correct(request);
      }
      if (at < 0) return _problem(404);
      if (request.method == 'PATCH') {
        final status = naming.isEmpty ? 200 : naming.removeAt(0);
        if (status == 0) throw http.ClientException('offline');
        if (status == 409) return _problem(409, 'urn:stube:problem:conflict');
        if (status > 1 && status != 200) return _problem(status);
        final body = jsonDecode(request.body) as Map<String, Object?>;
        people[at] = {
          ...people[at],
          'name': body['name'],
          'revision': (people[at]['revision']! as int) + 1,
        };
        if (status == 1) throw http.ClientException('offline');
      }
      final now = _json(people[at]);
      if (request.method == 'GET') await reading?.future;
      return now;
    }
    if (path == '/api/photos/v1/status') {
      if (statusOffline) throw http.ClientException('offline');
      return _json({
        'intelligence': {
          'semantic': {'enabled': false, 'reading': false},
          'worker': {'state': worker},
          'faces': ?faces,
        },
      });
    }
    if (path == '/api/v1/settings/photos/household') {
      final status = switching.isEmpty ? 200 : switching.removeAt(0);
      if (status == 0) throw http.ClientException('offline');
      if (status > 1 && status != 200) return _problem(status);
      final body = jsonDecode(request.body) as Map<String, Object?>;
      faces = {...faces!, 'enabled': body['face_recognition']};
      if (body['face_recognition'] == false) {
        faces!['data'] = 'stored';
        people = [];
      }
      if (status == 1) throw http.ClientException('offline');
      return _json({'household': body, 'account': <String, Object?>{}});
    }
    if (path == '/api/photos/v1/timeline/buckets') {
      if (offline) throw http.ClientException('offline');
      if (photosStatus == 404) {
        return _problem(404, 'urn:stube:problem:not-found');
      }
      return _json({
        'buckets': [
          if (_shown(url) case final shown when shown.isNotEmpty)
            {'count': shown.length, 'etag': '$shown', 'key': '2026-07'},
        ],
      });
    }
    if (path.startsWith('/api/photos/v1/timeline/buckets/')) {
      return _json({
        'key': '2026-07',
        'items': [
          for (final n in _shown(url))
            {
              'archived': false,
              'favourite': false,
              'has_motion': false,
              'id': 'stube:photos:asset:${_uuid(n)}',
              'kind': 'photo',
              'taken_local': '2026-07-04T${n.toString().padLeft(2, '0')}:00:00',
              'thumb_v': '1',
            },
        ],
      });
    }
    return _json({
      'items': [
        if (path == '/api/photos/v1/albums')
          {
            'count': 1,
            'description': '',
            'id': 'album-garden',
            'role': 'owner',
            'shared': false,
            'title': 'Garden',
            'updated_at': '2026-01-01T00:00:00Z',
          },
      ],
      'next_cursor': null,
    });
  });

  static int _n(String id) => int.parse(id.split('-').last);

  List<int> _shown(Uri url) =>
      photos[_n(url.queryParameters['person']!)] ?? const [];

  http.Response _correct(http.Request request) {
    final status = correcting.isEmpty ? 200 : correcting.removeAt(0);
    if (status == 0) throw http.ClientException('offline');
    if (status > 1 && status != 200) return _problem(status);
    final parts = request.url.path.split('/');
    final n = _n(parts[5]);
    final body = jsonDecode(request.body) as Map<String, Object?>;
    void forget(int gone) {
      photos.remove(gone);
      people.removeWhere((person) => _n('${person['id']}') == gone);
    }

    if (parts.last == 'remove') {
      final assets = (body['assets']! as List).cast<String>();
      photos[n]!.removeWhere(assets.map(_n).contains);
      if (photos[n]!.isEmpty) forget(n);
      return _json({'assets': assets});
    }
    final other = _n((body['sources']! as List).single as String);
    final at = people.indexWhere((person) => _n('${person['id']}') == n);
    final source = people.firstWhere(
      (person) => _n('${person['id']}') == other,
    );
    photos[n] = {...photos[n]!, ...photos[other]!}.toList();
    people[at] = {
      ...people[at],
      'name': people[at]['name'] ?? source['name'],
      'revision': 2,
    };
    final joined = people[at];
    forget(other);
    if (status == 1) throw http.ClientException('offline');
    return _json(joined);
  }

  static http.Response _json(Object body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );

  static http.Response _problem(
    int status, [
    String type = 'urn:stube:problem:test',
  ]) => http.Response(
    jsonEncode({'type': type, 'title': 'Not now', 'status': status}),
    status,
    headers: {'content-type': 'application/problem+json'},
  );
}

void main() {
  late Directory locks;
  late _Server server;
  late bool active;
  late int signIns;

  setUpAll(loadBundledFont);

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-people');
    server = _Server();
    active = true;
    signIns = 0;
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

  /// Shows [home], keeping the pages above it when the app was there before.
  Future<void> show(
    WidgetTester tester,
    Widget home, [
    StubeLanguage language = StubeLanguage.english,
  ]) async {
    await tester.pumpWidget(
      StubeLanguageScope(
        language: language,
        chosen: language,
        child: MaterialApp(
          theme: StubeTheme.light(),
          locale: language.locale,
          supportedLocales: const [Locale('en'), Locale('de')],
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          home: home,
        ),
      ),
    );
  }

  Widget albums(AccountSession session, {bool asksToSignIn = true}) =>
      StubeTranslated(
        child: Scaffold(
          body: OwnerAlbumsSection(
            session: session,
            httpClient: server.client,
            isSessionActive: (_) => active,
            onAuthenticationFailure: (_) async {},
            onSignInAgain: asksToSignIn ? (_) async => signIns++ : null,
            retryDeadline: (_) => null,
            onRetryAfter: (_, _) {},
            fillsPage: true,
          ),
        ),
      );

  Future<void> start(
    WidgetTester tester, {
    StubeLanguage language = StubeLanguage.english,
    bool albumsOnly = false,
    bool asksToSignIn = true,
  }) async {
    final session = await albumSession(
      tester,
      accountId: subject,
      locks: locks,
    );
    await show(
      tester,
      albumsOnly
          ? albums(session, asksToSignIn: asksToSignIn)
          : SignedInScreen(
              session: session,
              httpClient: server.client,
              isSessionActive: (AccountSession _) => active,
              onAuthenticationFailure: (_) async {},
              onReauthenticate: (_) {},
              libraryContentBuilder: (_) => const Text('The library'),
            ),
      language,
    );
    await settle(tester);
    if (albumsOnly) return;
    await tap(tester, find.bySemanticsLabel(RegExp('^Alb(ums|en)\nTab ')));
  }

  Future<void> enter(WidgetTester tester, String name) async {
    await tester.enterText(find.byType(TextField), name);
    await tap(tester, find.widgetWithText(FilledButton, 'Save'));
  }

  final row = find.widgetWithText(ListTile, 'People');

  testWidgets('a_member_names_somebody_and_sees_their_photos', (tester) async {
    await start(tester);
    await tap(tester, row);
    expect(find.text('Who is this?'), findsOneWidget);
    expect(find.text('Ben'), findsOneWidget);
    expect(server.where('GET', '/faces/${_uuid(1)}/thumbnail'), hasLength(1));

    await tap(tester, find.text('Who is this?'));
    final asked = server.where('GET', '/timeline/buckets');
    expect(asked, hasLength(2));
    for (final request in asked) {
      expect(
        request.url.queryParameters['person'],
        'stube:photos:person:${_uuid(1)}',
      );
    }
    expect(find.byTooltip('Rename'), findsNothing);

    await tap(tester, find.text('Add name'));
    expect(
      find.textContaining('Everyone in the household who sees a photo'),
      findsOneWidget,
    );
    await enter(tester, '  Anna ');
    expect(find.byType(AlertDialog), findsNothing);
    expect(find.text('Anna'), findsOneWidget);
    expect(find.byTooltip('Rename'), findsOneWidget);
    final sent = server.where('PATCH', '/persons/').single;
    expect(jsonDecode(sent.body), {'name': 'Anna'});
    expect(sent.headers['if-match'], '"1"');

    await tap(tester, find.byTooltip('Back to People'));
    expect(find.widgetWithText(InkWell, 'Anna'), findsOneWidget);
    expect(find.text('Who is this?'), findsNothing);
    await tester.binding.handlePopRoute();
    await settle(tester);
    expect(find.text('Garden'), findsOneWidget);
  });

  testWidgets('no_row_for_a_guest_an_older_server_or_nobody_found', (
    tester,
  ) async {
    server.peopleStatus = 403;
    await start(tester);
    expect(find.text('Garden'), findsOneWidget);
    expect(row, findsNothing);
    for (final answer in [404, 200]) {
      server.peopleStatus = answer;
      server.people = [];
      await tap(tester, find.byTooltip('Album list options'));
      await tap(tester, find.text('Refresh albums'));
      expect(row, findsNothing);
    }
  });

  testWidgets('an_admin_switches_recognition_on_and_off', (tester) async {
    server
      ..people = []
      ..faces = {'enabled': false, 'data': 'none'};
    await start(tester);
    await tap(tester, row);
    expect(find.textContaining('still stored'), findsNothing);
    await tap(tester, find.text('Switch on'));
    expect(
      find.textContaining('Ask the people in your photos first'),
      findsOneWidget,
    );
    expect(server.where('PATCH', '/settings/'), isEmpty);

    server.people = [_Server._person(2, 'Ben')];
    await tap(tester, find.widgetWithText(FilledButton, 'Switch on').last);
    final on = server.where('PATCH', '/settings/photos/household').single;
    expect(jsonDecode(on.body), {'face_recognition': true});
    expect(find.text('Ben'), findsOneWidget);

    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Stop finding people'));
    await tap(tester, find.text('Switch off'));
    expect(jsonDecode(server.where('PATCH', '/settings/').last.body), {
      'face_recognition': false,
    });
    expect(find.text('Ben'), findsNothing);
    expect(find.textContaining('still stored'), findsOneWidget);
    expect(find.text('Switch on'), findsOneWidget);
  });

  testWidgets('a_switch_without_an_answer_shows_how_it_is', (tester) async {
    server
      ..people = []
      ..faces = {'enabled': false, 'data': 'none'}
      ..switching.addAll([1, 1, 1, 1]);
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Switch on'));
    await tap(tester, find.widgetWithText(FilledButton, 'Switch on').last);
    expect(find.text('That did not work. Try again.'), findsOneWidget);
    server.offline = server.statusOffline = true;
    await tap(tester, find.text('Cancel'));
    server.offline = server.statusOffline = false;
    await tap(tester, find.text('Try again'));
    expect(find.text('No people yet'), findsOneWidget);
    expect(find.text('Switch on'), findsNothing);
  });

  testWidgets('a_page_that_cannot_know_claims_nothing', (tester) async {
    server
      ..people = []
      ..faces = {'enabled': true, 'data': 'stored'};
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Stop finding people'));
    server.statusOffline = true;
    await tap(tester, find.text('Switch off'));
    expect(find.text('No people yet'), findsNothing);
    expect(find.byTooltip('More actions'), findsNothing);
    server.statusOffline = false;
    await tap(tester, find.text('Try again'));
    expect(find.textContaining('still stored'), findsOneWidget);
    expect(find.text('Switch on'), findsOneWidget);
  });

  testWidgets('trying_again_also_finds_who_came_meanwhile', (tester) async {
    server
      ..people = []
      ..faces = {'enabled': true, 'data': 'stored'};
    await start(tester);
    server.statusOffline = true;
    await tap(tester, row);
    server
      ..statusOffline = false
      ..people = [_Server._person(2, 'Ben')];
    await tap(tester, find.text('Try again'));
    expect(find.text('Ben'), findsOneWidget);
  });

  testWidgets('who_may_not_switch_any_more_is_told_so', (tester) async {
    server
      ..people = []
      ..faces = {'enabled': false, 'data': 'none'}
      ..switching.add(403);
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Switch on'));
    await tap(tester, find.widgetWithText(FilledButton, 'Switch on').last);
    expect(
      find.text('Only somebody who manages the household can change this.'),
      findsOneWidget,
    );
    await tap(tester, find.widgetWithText(FilledButton, 'Switch on').last);
    expect(server.where('PATCH', '/settings/'), hasLength(1));
  });

  testWidgets('only_an_admin_with_a_worker_is_offered_recognition', (
    tester,
  ) async {
    server
      ..people = []
      ..faces = {'enabled': false};
    await start(tester);
    expect(row, findsNothing);
    server
      ..faces = {'enabled': false, 'data': 'none'}
      ..worker = 'not-configured';
    await tap(tester, find.byTooltip('Album list options'));
    await tap(tester, find.text('Refresh albums'));
    expect(row, findsNothing);

    // Switched on before the worker was taken away: it can be stopped, and not started again.
    server.faces = {'enabled': true, 'data': 'stored'};
    await tap(tester, find.byTooltip('Album list options'));
    await tap(tester, find.text('Refresh albums'));
    await tap(tester, row);
    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Stop finding people'));
    await tap(tester, find.text('Switch off'));
    expect(find.textContaining('the photo worker is not'), findsOneWidget);
    expect(find.textContaining('still stored'), findsOneWidget);
    expect(find.text('Switch on'), findsNothing);
  });

  testWidgets('a_member_is_not_offered_to_stop_it', (tester) async {
    server.faces = {'enabled': true};
    await start(tester);
    await tap(tester, row);
    expect(find.text('Ben'), findsOneWidget);
    expect(find.byTooltip('More actions'), findsNothing);
  });

  testWidgets('the_switch_leaves_with_the_session', (tester) async {
    server
      ..people = []
      ..faces = {'enabled': false, 'data': 'none'};
    await start(tester, albumsOnly: true);
    await tap(tester, row);
    await tap(tester, find.text('Switch on'));
    await show(tester, const SizedBox());
    await settle(tester);
    expect(find.byType(AlertDialog), findsNothing);
    expect(find.byType(PeoplePage), findsNothing);
  });

  testWidgets('more_people_come_while_scrolling_and_a_failure_can_be_retried', (
    tester,
  ) async {
    server.people = [for (var n = 1; n <= 150; n++) _Server._person(n, 'P$n')];

    await start(tester);
    await tap(tester, row);
    expect(server.where('GET', 'v1/persons'), hasLength(2));
    server.offline = true;
    await tester.fling(
      find.byType(CustomScrollView),
      const Offset(0, -9000),
      9000,
    );
    await settle(tester);
    expect(find.text('More people could not be loaded.'), findsOneWidget);
    server.offline = false;
    await tap(tester, find.text('Try again'));
    await tester.fling(
      find.byType(CustomScrollView),
      const Offset(0, -9000),
      9000,
    );
    await settle(tester);
    expect(find.text('P150'), findsOneWidget);
  });

  testWidgets('a_list_that_cannot_be_read_tries_again', (tester) async {
    await start(tester);
    server.offline = true;
    await tap(tester, row);
    expect(find.text('No people yet'), findsNothing);
    server.offline = false;
    await tap(tester, find.text('Try again'));
    expect(find.text('Ben'), findsOneWidget);
  });

  testWidgets('a_lost_answer_is_asked_for_with_the_same_key', (tester) async {
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Ben'));
    await tap(tester, find.byTooltip('Rename'));
    // The client sends it twice by itself.
    server.naming.addAll([0, 0]);
    await enter(tester, 'Benjamin');
    expect(
      find.text('The name could not be saved. Try again.'),
      findsOneWidget,
    );
    await tap(tester, find.widgetWithText(FilledButton, 'Save'));
    expect(find.text('Benjamin'), findsOneWidget);
    final sent = server.where('PATCH', '/persons/');
    expect(sent, hasLength(3));
    expect({
      for (final request in sent) request.headers['idempotency-key'],
    }, hasLength(1));
  });

  testWidgets('says_that_somebody_was_faster_and_saves_when_asked_again', (
    tester,
  ) async {
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Who is this?'));
    await tap(tester, find.text('Add name'));
    server.people[0] = _Server._person(1, 'Hanna', revision: 2);
    server.naming.add(412);
    await enter(tester, 'Anna');
    expect(find.textContaining('Somebody changed this person'), findsOneWidget);
    await tap(tester, find.widgetWithText(FilledButton, 'Save'));
    expect(find.byType(AlertDialog), findsNothing);
    expect(find.text('Anna'), findsOneWidget);
    expect(server.where('PATCH', '/persons/').last.headers['if-match'], '"2"');
  });

  testWidgets('a_name_that_cannot_be_used_is_explained', (tester) async {
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Who is this?'));
    await tap(tester, find.text('Add name'));
    await enter(tester, ' ');
    expect(find.text('Enter a name'), findsOneWidget);
    await enter(tester, 'a' * 101);
    expect(find.text('Use at most 100 characters'), findsOneWidget);
    expect(server.where('PATCH', '/persons/'), isEmpty);
    server.naming.addAll([400, 404]);
    await enter(tester, 'Anna');
    expect(find.textContaining('This name cannot be used'), findsOneWidget);
    await enter(tester, 'Anna B');
    expect(find.text("This person isn't here any more."), findsNWidgets(2));
  });

  testWidgets('a_name_is_taken_away', (tester) async {
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Ben'));
    await tap(tester, find.byTooltip('Rename'));
    await enter(tester, '');
    expect(jsonDecode(server.where('PATCH', '/persons/').single.body), {
      'name': null,
    });
    expect(find.text('Add name'), findsOneWidget);
  });

  Finder photo(int n) => find.byWidgetPredicate(
    (widget) => widget is StubeMediaTile && widget.item.id.endsWith(_uuid(n)),
  );

  /// Chooses the photo [n] on the page of Ben and asks to take him off it.
  Future<void> notThem(WidgetTester tester, int n) async {
    await tester.longPress(photo(n));
    await settle(tester);
    await tap(tester, find.bySemanticsLabel('Not this person').first);
  }

  final takeOff = find.widgetWithText(FilledButton, 'Take off this page');

  testWidgets('a_name_given_in_a_photo_is_on_the_page_below', (tester) async {
    server.faces = {'enabled': true};
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Who is this?'));
    await tap(tester, photo(9));
    await tap(tester, find.byTooltip('Show faces'));
    await tap(
      tester,
      find.bySemanticsLabel('Who is this? Face 1 from the left'),
    );
    await settle(tester);
    await enter(tester, 'Lena');
    await tap(tester, find.byTooltip('Back to Library'));
    await settle(tester);
    expect(find.byTooltip('Rename'), findsOneWidget);
    expect(find.text('Lena'), findsOneWidget);
    await tap(tester, find.byTooltip('Back to People'));
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('Lena'), findsOneWidget);
    expect(find.text('Who is this?'), findsNothing);
  });

  testWidgets('photos_of_somebody_else_leave_the_page', (tester) async {
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Ben'));
    await notThem(tester, 9);
    expect(find.text('Is this somebody else?'), findsOneWidget);
    await tap(tester, find.text('Cancel'));
    expect(server.where('POST', '/persons/'), isEmpty);

    await tap(tester, find.bySemanticsLabel('Not this person').first);
    await tap(tester, takeOff);
    expect(find.text('1 photo taken off this person'), findsOneWidget);
    expect(photo(9), findsNothing);
    expect(photo(10), findsOneWidget);
    // The selection is over.
    expect(find.byTooltip('Back to People'), findsOneWidget);
    expect(jsonDecode(server.where('POST', '/remove').single.body), {
      'assets': ['stube:photos:asset:${_uuid(9)}'],
    });
  });

  testWidgets('the_page_closes_when_nobody_is_left_on_it', (tester) async {
    server.photos[2] = [9];
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Ben'));
    await notThem(tester, 9);
    await tap(tester, takeOff);
    expect(find.byType(PersonPage), findsNothing);
    expect(find.byType(PeoplePage), findsOneWidget);
    expect(find.text('Ben'), findsNothing);
  });

  testWidgets('a_lost_correction_is_asked_for_with_the_same_key', (
    tester,
  ) async {
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Ben'));
    await notThem(tester, 9);
    server.correcting.addAll([0, 0]);
    await tap(tester, takeOff);
    expect(find.text('That did not work. Try again.'), findsOneWidget);
    expect(find.text('1 photo taken off this person'), findsNothing);
    await tap(tester, takeOff);
    expect(photo(9), findsNothing);
    final sent = server.where('POST', '/remove');
    expect(sent, hasLength(3));
    expect({
      for (final request in sent) request.headers['idempotency-key'],
    }, hasLength(1));
  });

  testWidgets('two_entries_become_one_person', (tester) async {
    server.photos[1] = [11];
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Who is this?'));
    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Same person as…'));
    await settle(tester);
    expect(find.text('Who is the same person?'), findsOneWidget);
    // Nobody is the same as themselves.
    expect(find.text('Who is this?'), findsNothing);

    await tap(tester, find.text('Ben'));
    expect(find.textContaining('shown as Ben'), findsOneWidget);
    expect(find.textContaining('cannot be undone'), findsOneWidget);
    server.correcting.addAll([0, 0]);
    final confirm = find.widgetWithText(FilledButton, 'Make one person');
    await tap(tester, confirm);
    expect(find.text('That did not work. Try again.'), findsOneWidget);
    // Also after going back it is the same request.
    await tap(tester, find.text('Cancel'));
    await tap(tester, find.text('Ben'));
    await tap(tester, confirm);

    expect(find.text('Who is the same person?'), findsNothing);
    expect(find.widgetWithText(StubePageBar, 'Ben'), findsOneWidget);
    for (final n in [9, 10, 11]) {
      expect(photo(n), findsOneWidget);
    }
    expect({
      for (final request in server.where('POST', '/merge'))
        request.headers['idempotency-key'],
    }, hasLength(1));
    await tester.binding.handlePopRoute();
    await settle(tester);
    await settle(tester);
    expect(find.text('Ben'), findsOneWidget);
    expect(find.text('Who is this?'), findsNothing);
  });

  testWidgets('says_which_name_goes_away_and_that_one_is_gone', (tester) async {
    server.people[0] = _Server._person(1, 'Benny');
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Ben'));
    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Same person as…'));
    await tap(tester, find.text('Benny'));
    expect(find.textContaining('The name Benny goes away.'), findsOneWidget);
    server.correcting.add(404);
    await tap(tester, find.widgetWithText(FilledButton, 'Make one person'));
    expect(find.text("One of them isn't here any more."), findsOneWidget);
  });

  testWidgets('the_choice_leaves_with_the_session', (tester) async {
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Ben'));
    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Same person as…'));
    await tap(tester, find.text('Who is this?'));
    active = false;
    await tester.pumpWidget(
      MaterialApp(theme: StubeTheme.light(), home: const Text('Signed out')),
    );
    await settle(tester);
    expect(find.text('Signed out'), findsOneWidget);
    expect(find.byType(PeoplePage, skipOffstage: false), findsNothing);
    expect(find.byType(AlertDialog), findsNothing);
  });

  testWidgets('the_pages_leave_with_the_session', (tester) async {
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Ben'));
    await tap(tester, find.byTooltip('Rename'));
    active = false;
    await show(tester, const Text('Signed out'));
    await settle(tester);
    await settle(tester);
    expect(find.text('Signed out'), findsOneWidget);
    expect(find.text('Ben'), findsNothing);
    expect(find.byType(AlertDialog), findsNothing);
  });

  testWidgets('the_pages_leave_with_another_household', (tester) async {
    await start(tester, albumsOnly: true);
    await tap(tester, row);
    await tap(tester, find.text('Ben'));
    await tap(tester, find.byTooltip('Rename'));
    server.people = [];
    final other = await albumSession(
      tester,
      accountId: subject,
      locks: locks,
      household: 'another',
    );
    await show(tester, albums(other));
    await settle(tester);
    await settle(tester);
    expect(find.byType(OwnerAlbumsSection), findsOneWidget);
    expect(find.text('Ben'), findsNothing);
    expect(find.byType(AlertDialog), findsNothing);
  });

  testWidgets('a_name_typed_back_after_a_lost_answer_is_sent', (tester) async {
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Ben'));
    await tap(tester, find.byTooltip('Rename'));
    // The server saved it, and refuses the repeat of the client as still running.
    server.naming.addAll([1, 409, 409]);
    await enter(tester, 'Bob');
    expect(
      find.text('The name could not be saved. Try again.'),
      findsOneWidget,
    );
    server.naming.add(412);
    await enter(tester, 'Ben');
    expect(find.textContaining('now called Bob'), findsOneWidget);
    await tap(tester, find.widgetWithText(FilledButton, 'Save'));
    expect(find.byType(AlertDialog), findsNothing);
    expect(server.people[1]['name'], 'Ben');
  });

  testWidgets('a_name_that_is_still_being_saved_keeps_its_key', (tester) async {
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Ben'));
    await tap(tester, find.byTooltip('Rename'));
    server.naming.addAll([409, 409]);
    await enter(tester, 'Bob');
    await tap(tester, find.widgetWithText(FilledButton, 'Save'));
    expect(find.byType(AlertDialog), findsNothing);
    expect({
      for (final request in server.where('PATCH', '/persons/'))
        request.headers['idempotency-key'],
    }, hasLength(1));
  });

  testWidgets('somebody_who_is_gone_is_said_to_be_gone', (tester) async {
    await start(tester);
    await tap(tester, row);
    server.photosStatus = 404;
    await tap(tester, find.text('Ben'));
    expect(find.text("This person isn't here any more."), findsOneWidget);
    expect(find.textContaining('turned off'), findsNothing);
    expect(find.byTooltip('Rename'), findsNothing);
    await tester.binding.handlePopRoute();
    await settle(tester);
    await settle(tester);
    expect(find.text('Who is this?'), findsOneWidget);
    expect(find.text('Ben'), findsNothing);
  });

  // Hub asks for no new sign-in from here.
  for (final asks in [true, false]) {
    testWidgets('the_photos_stay_when_they_cannot_be_read_again, $asks', (
      tester,
    ) async {
      await start(tester, albumsOnly: true, asksToSignIn: asks);
      await tap(tester, row);
      await tap(tester, find.text('Ben'));
      expect(find.byType(StubeMediaTile), findsNWidgets(2));
      server.offline = true;
      tester.binding
        ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
        ..handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await settle(tester);
      expect(find.byType(StubeMediaTile), findsNWidgets(2));
    });
  }

  /// Opens Ben and the question whether Who is this? is the same person.
  Future<void> askSame(WidgetTester tester, {required String of}) async {
    await tap(tester, find.text(of));
    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Same person as…'));
  }

  Future<void> back(WidgetTester tester) async {
    await tester.binding.handlePopRoute();
    await settle(tester);
    await settle(tester);
  }

  testWidgets('a_merge_without_an_answer_shows_what_became_of_it', (
    tester,
  ) async {
    await start(tester);
    await tap(tester, row);
    await askSame(tester, of: 'Who is this?');
    await tap(tester, find.text('Ben'));
    // The server merges, and no answer arrives, also not to the repeat of the client.
    server.correcting.addAll([1, 0]);
    await tap(tester, find.widgetWithText(FilledButton, 'Make one person'));
    await tap(tester, find.text('Cancel'));
    await settle(tester);

    expect(find.text('Who is the same person?'), findsNothing);
    expect(find.widgetWithText(StubePageBar, 'Ben'), findsOneWidget);
    expect(photo(10), findsOneWidget);
    await back(tester);
    expect(find.text('Who is this?'), findsNothing);
    expect(find.text('Ben'), findsOneWidget);
  });

  testWidgets('nobody_who_is_gone_stays_in_the_choice', (tester) async {
    await start(tester);
    await tap(tester, row);
    await askSame(tester, of: 'Who is this?');
    await tap(tester, find.text('Ben'));
    server.people.removeAt(1);
    server.correcting.add(404);
    await tap(tester, find.widgetWithText(FilledButton, 'Make one person'));
    await tap(tester, find.text('Cancel'));
    await settle(tester);

    expect(find.text('Who is the same person?'), findsNothing);
    await back(tester);
    expect(find.text('Who is this?'), findsOneWidget);
    expect(find.text('Ben'), findsNothing);
  });

  testWidgets('photos_of_somebody_who_is_gone_leave_the_screen', (
    tester,
  ) async {
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Ben'));
    server.correcting.add(404);
    await notThem(tester, 9);
    await tap(tester, takeOff);
    await tap(tester, find.text('Cancel'));
    expect(find.text("This person isn't here any more."), findsOneWidget);
    expect(find.byType(StubeMediaTile), findsNothing);
    await back(tester);
    expect(find.text('Ben'), findsNothing);
  });

  testWidgets('the_choice_offers_to_sign_in_again', (tester) async {
    await start(tester, albumsOnly: true);
    await tap(tester, row);
    server.peopleStatus = 401;
    await askSame(tester, of: 'Ben');
    await tap(tester, find.text('Sign in again'));
    expect(signIns, 1);
  });

  testWidgets('a_late_answer_keeps_the_newer_name', (tester) async {
    await start(tester);
    await tap(tester, row);
    await tap(tester, find.text('Ben'));
    final late = server.reading = Completer<void>();
    await notThem(tester, 9);
    await tap(tester, takeOff);
    await tap(tester, find.byTooltip('Rename'));
    await enter(tester, 'Benjamin');
    late.complete();
    await settle(tester);
    expect(find.widgetWithText(StubePageBar, 'Benjamin'), findsOneWidget);
  });

  testWidgets('a_refused_sign_in_can_be_renewed_from_the_list', (tester) async {
    await start(tester, albumsOnly: true);
    server.peopleStatus = 401;
    await tap(tester, row);
    await tap(tester, find.text('Sign in again'));
    expect(signIns, 1);
    server.peopleStatus = 200;
    await tap(tester, find.text('Try again'));
    expect(find.text('Ben'), findsOneWidget);
  });

  testWidgets('the_pages_are_german_and_formal', (tester) async {
    await start(tester, language: StubeLanguage.germanFormal);
    await tap(tester, find.widgetWithText(ListTile, 'Personen'));
    await tap(tester, find.text('Wer ist das?'));
    await tap(tester, find.text('Namen hinzufügen'));
    await tap(tester, find.text('Speichern'));
    expect(find.text('Geben Sie einen Namen ein'), findsOneWidget);
  });

  for (final language in StubeLanguage.values) {
    testWidgets('the_pages_fit_large_text, ${language.name}', (tester) async {
      useLargeTextPhone(tester);
      server.people[1] = _Server._person(2, 'Maximiliane von Hohenstein');
      await start(tester, language: language, albumsOnly: true);
      final german = language != StubeLanguage.english;
      await tap(
        tester,
        find.widgetWithText(ListTile, german ? 'Personen' : 'People'),
      );
      expectReadable(tester);
      await tap(tester, find.text(german ? 'Wer ist das?' : 'Who is this?'));
      expectReadable(tester);
      await tap(tester, find.text(german ? 'Namen hinzufügen' : 'Add name'));
      await tap(tester, find.text(german ? 'Speichern' : 'Save'));
      expectReadable(tester);
      await tap(tester, find.text(german ? 'Abbrechen' : 'Cancel'));
      await tester.longPress(photo(9));
      await settle(tester);
      expectReadable(tester);
      await tester.binding.handlePopRoute();
      await settle(tester);
      await tap(
        tester,
        find.byTooltip(german ? 'Weitere Aktionen' : 'More actions'),
      );
      await tap(
        tester,
        find.text(german ? 'Dieselbe Person wie …' : 'Same person as…'),
      );
      expectReadable(tester);
      await tap(tester, find.text('Maximiliane von Hohenstein'));
      expectReadable(tester);
    });

    testWidgets('a_person_from_a_link_fits_large_text, ${language.name}', (
      tester,
    ) async {
      useLargeTextPhone(tester);
      final session = await albumSession(
        tester,
        accountId: subject,
        locks: locks,
      );
      Future<void> open(int person) => show(
        tester,
        PhotosLinkedPerson(
          key: ValueKey(person),
          id: '${_Server._person(person, null)['id']}',
          session: session,
          httpClient: server.client,
          isCurrent: () => active,
          onAuthenticationFailure: (_) async {},
        ),
        language,
      );
      await open(2);
      expectReadable(tester);
      await settle(tester);
      expect(find.byType(PersonPage), findsOneWidget);
      expectReadable(tester);
      await open(99);
      await settle(tester);
      expect(find.byType(PersonPage), findsNothing);
      expect(find.byType(StubeEmptyState), findsOneWidget);
      expectReadable(tester);
    });

    testWidgets('the_switch_fits_large_text, ${language.name}', (tester) async {
      useLargeTextPhone(tester);
      server
        ..people = []
        ..faces = {'enabled': false, 'data': 'stored'};
      await start(tester, language: language, albumsOnly: true);
      final german = language != StubeLanguage.english;
      await tap(
        tester,
        find.widgetWithText(ListTile, german ? 'Personen' : 'People'),
      );
      expectReadable(tester);
      await tap(tester, find.text(german ? 'Einschalten' : 'Switch on'));
      expectReadable(tester);
      await tap(tester, find.text(german ? 'Einschalten' : 'Switch on').last);
      await tap(
        tester,
        find.byTooltip(german ? 'Weitere Aktionen' : 'More actions'),
      );
      await tap(
        tester,
        find.text(
          german ? 'Personen nicht mehr erkennen' : 'Stop finding people',
        ),
      );
      expectReadable(tester);
    });
  }
}
