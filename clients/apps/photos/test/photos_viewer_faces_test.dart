// Who is in a photo, in the viewer that Stube Photos and Hub share.

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/src/person_page.dart';
import 'package:stube_photos/src/photo_faces.dart';
import 'package:stube_photos/src/who_is_this_dialog.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import '../../../packages/stube_ui/test/support/large_text.dart';
import 'support/album_session.dart';
import 'support/app_fixture.dart';
import 'support/bundled_font.dart';

String _uuid(int n) =>
    '00000000-0000-7000-8000-${n.toString().padLeft(12, '0')}';
String _person(int n) => 'stube:photos:person:${_uuid(n)}';
String _face(int n) => 'stube:photos:face:${_uuid(n)}';

PhotosTimelineBucketItem _photo(int n, {bool motion = false}) =>
    PhotosTimelineBucketItem(
      id: 'stube:photos:asset:${_uuid(n)}',
      kind: 'photo',
      thumbV: 'v1',
      favourite: false,
      takenLocal: '2026-07-04T12:00:00',
      hasMotion: motion,
      archived: false,
    );

/// A household where Anna and Ben have a name and person 3 has none.
class _Server {
  _Server(this.picture);

  final Uint8List picture;
  bool on = true;
  int facesStatus = 200;
  int infoStatus = 200;
  final hidden = <int>{};

  /// The answers to the next changes: 0 for a lost one.
  final changing = <int>[];
  final names = <int, String?>{1: 'Anna', 2: 'Ben', 3: null};

  /// Who each face of photo 1 is, from left to right.
  final faces = <int, int?>{11: 1, 12: 3, 13: null};
  final boxes = <int, (double, double, double, double)>{
    11: (.1, .2, .2, .3),
    12: (.45, .2, .2, .3),
    13: (.7, .6, .25, .35),
  };
  final requests = <http.Request>[];

  Iterable<http.Request> get changes => requests.where(
    (request) =>
        request.method != 'GET' && request.url.path.startsWith('/api/photos/'),
  );

  Map<String, Object?> _personOf(int n) => {
    'id': _person(n),
    'name': names[n],
    'hidden': hidden.contains(n),
    'revision': 4,
    'cover': {
      'face': _face(10 + n),
      'asset': _photo(1).id,
      'box': {'x': .1, 'y': .1, 'width': .2, 'height': .2},
    },
  };

  Map<String, Object?> _faceOf(int n) {
    final (x, y, width, height) = boxes[n]!;
    return {
      'id': _face(n),
      'box': {'x': x, 'y': y, 'width': width, 'height': height},
      if (faces[n] case final who?)
        'person': {'id': _person(who), 'name': names[who]},
    };
  }

  static int _n(String id) => int.parse(id.split('-').last);

  late final client = MockClient((request) async {
    requests.add(request);
    final path = request.url.path;
    if (path.contains('/thumbnail')) return http.Response.bytes(picture, 200);
    if (path == '/api/photos/v1/status') {
      return _json({
        'intelligence': {
          'semantic': {'enabled': false, 'reading': false},
          'faces': {'enabled': on},
        },
      });
    }
    if (path.startsWith('/api/photos/v1/assets/') && path.endsWith('/faces')) {
      if (facesStatus != 200) return _problem(facesStatus);
      return _json({
        'items': [
          if (path.contains(_uuid(1)))
            for (final n in faces.keys) _faceOf(n),
        ],
      });
    }
    if (path.startsWith('/api/photos/v1/assets/')) {
      if (infoStatus != 200) return _problem(infoStatus);
      return _json({
        'account_state': {
          'archived': false,
          'favourite': false,
          'hidden': false,
        },
        'camera': <String, Object?>{},
        'file_name': 'IMG_1.JPG',
        'has_motion': false,
        'height': 300,
        'width': 400,
        'id': _photo(1).id,
        'kind': 'photo',
        'media_type': 'image/jpeg',
        'revision': 1,
        'size': 1000,
        'sources': {'description': 'file', 'location': 'file', 'taken': 'file'},
        'state': 'ready',
        'taken_at': '2026-07-04T10:00:00Z',
        'taken_local': '2026-07-04T12:00:00',
      });
    }
    if (path == '/api/photos/v1/persons') {
      final q = (request.url.queryParameters['q'] ?? '').toLowerCase();
      return _json({
        'items': [
          for (final n in names.keys)
            if (q.isEmpty || (names[n] ?? '').toLowerCase().startsWith(q))
              _personOf(n),
        ],
        'next_cursor': null,
      });
    }
    if (request.method != 'GET' && path.startsWith('/api/photos/')) {
      return _change(request);
    }
    if (path.startsWith('/api/photos/v1/persons/')) {
      final n = _n(path);
      return names.containsKey(n) ? _json(_personOf(n)) : _problem(404);
    }
    if (path == '/api/photos/v1/timeline/buckets') {
      return _json({'buckets': <Object>[]});
    }
    return _problem(404);
  });

  http.Response _change(http.Request request) {
    final status = changing.isEmpty ? 200 : changing.removeAt(0);
    if (status == 0) throw http.ClientException('offline');
    if (status != 200) return _problem(status);
    final path = request.url.path.split('/');
    final body = jsonDecode(request.body) as Map<String, Object?>;
    final n = _n(path[5]);
    if (path.last == 'merge') {
      final gone = _n((body['sources']! as List).single as String);
      names.remove(gone);
      faces.updateAll((_, who) => who == gone ? n : who);
      return _json(_personOf(n));
    }
    if (path[4] == 'persons') {
      names[n] = body['name'] as String?;
      return _json(_personOf(n));
    }
    final who = body['person'] as String?;
    if (who != null) {
      faces[n] = _n(who);
    } else if (body['name'] case final String name) {
      names[9] = name;
      faces[n] = 9;
    } else {
      faces[n] = null;
    }
    return _json(_faceOf(n));
  }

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
  late _Server server;
  late Uint8List picture;
  late ValueNotifier<int> at;
  late ValueNotifier<int> ownership;
  late bool active;

  setUpAll(() async {
    await loadBundledFont();
    final recorder = ui.PictureRecorder();
    ui.Canvas(recorder).drawColor(
      ui.Color(StubeTheme.light().extension<StubeTokens>()!.colors.focus),
      ui.BlendMode.src,
    );
    final image = await recorder.endRecording().toImage(400, 300);
    picture = (await image.toByteData(format: ui.ImageByteFormat.png))!.buffer
        .asUint8List();
  });

  setUp(() {
    server = _Server(picture);
    at = ValueNotifier(1);
    ownership = ValueNotifier(0);
    active = true;
  });

  Finder frame(int n) => find.descendant(
    of: find.byType(FaceFrames),
    matching: find.byKey(ValueKey(_face(n))),
  );
  Finder drawn(int n) =>
      find.descendant(of: frame(n), matching: find.byType(InkWell));
  final show = find.byTooltip('Show faces');
  final surface = find.byKey(
    const ValueKey('photos-library-still-zoom-surface'),
  );

  Future<void> wait(WidgetTester tester) async {
    await settle(tester);
    for (final image in find.byType(Image).evaluate().toList()) {
      if (!image.mounted) continue;
      await tester.runAsync(
        () => precacheImage((image.widget as Image).image, image),
      );
    }
    await tester.pump();
  }

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.ensureVisible(finder);
    await tester.pump();
    await tester.tap(finder);
    // The photo below waits for a second tap first.
    await tester.pump(const Duration(milliseconds: 400));
    await wait(tester);
  }

  Future<void> open(
    WidgetTester tester, {
    StubeLanguage language = StubeLanguage.english,
    bool viewOnly = false,
    bool motion = false,
    bool signInAgain = false,
    Size? window = const Size(390, 844),
  }) async {
    if (window != null) {
      tester.view.physicalSize = window;
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
    }
    final locks = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-viewer-faces'),
    ))!;
    addTearDown(() => locks.deleteSync(recursive: true));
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
          home: const Scaffold(body: Text('Library')),
        ),
      ),
    );
    unawaited(
      tester
          .state<NavigatorState>(find.byType(Navigator))
          .push<void>(
            MaterialPageRoute<void>(
              builder: (_) => ValueListenableBuilder(
                valueListenable: at,
                builder: (_, n, _) => PhotosLibraryStillPreview(
                  session: session,
                  item: _photo(n, motion: motion),
                  isSessionActive: (_) => active,
                  isCurrent: () => at.value == n,
                  ownershipChanges: ownership,
                  viewOnly: viewOnly,
                  createClient: ({required session, required isCurrent}) =>
                      OwnerAlbumContentsClient(
                        session: session,
                        httpClient: server.client,
                        isCurrent: isCurrent,
                        onAuthenticationFailure: (_) async {},
                        endSessionOnAuthenticationFailure: false,
                      ),
                  onAssetDenied: () {},
                  onReauthenticationRequired: () {},
                  retryDeadline: () => null,
                  onRetryAfter: (_) {},
                  onSignInAgain: signInAgain ? () {} : null,
                ),
              ),
            ),
          ),
    );
    await wait(tester);
  }

  /// Opens the question about face [n] from its frame.
  Future<void> ask(WidgetTester tester, int n) async {
    if (show.evaluate().isNotEmpty) await tap(tester, show);
    await tap(tester, drawn(n));
  }

  Future<void> save(WidgetTester tester, [String? name]) async {
    if (name != null) {
      await tester.enterText(find.byType(TextField), name);
      await wait(tester);
    }
    await tap(tester, find.widgetWithText(FilledButton, 'Save'));
  }

  List<Object?> sent(http.Request request) => [
    '${request.method} ${request.url.path.replaceFirst('/api/photos/v1/', '')}',
    jsonDecode(request.body),
  ];

  testWidgets('a_button_shows_and_hides_the_frames', (tester) async {
    await open(tester);
    expect(drawn(11), findsNothing);
    await tap(tester, show);
    for (final n in [11, 12, 13]) {
      expect(drawn(n), findsOneWidget);
    }
    expect(find.text('Anna'), findsOneWidget);
    expect(find.text('?'), findsNWidgets(2));
    expect(find.bySemanticsLabel('Anna'), findsOneWidget);
    expect(
      find.bySemanticsLabel('Who is this? Face 2 from the left'),
      findsOneWidget,
    );
    await tap(tester, find.byTooltip('Hide faces'));
    expect(drawn(11), findsNothing);
    expect(find.text('Anna'), findsNothing);
  });

  testWidgets('a_mouse_shows_the_face_it_points_at', (tester) async {
    await open(tester);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    await mouse.moveTo(tester.getCenter(frame(12)));
    await tester.pump();
    expect(find.text('Who is this?'), findsOneWidget);
    expect(drawn(11), findsNothing);
    await mouse.moveTo(tester.getCenter(frame(11)));
    await tester.pump();
    expect(find.text('Anna'), findsOneWidget);
    expect(drawn(12), findsNothing);
    await mouse.moveTo(Offset.zero);
    await tester.pump();
    expect(find.text('Anna'), findsNothing);
  });

  testWidgets('frames_stay_on_the_faces', (tester) async {
    await open(tester);
    await tap(tester, show);
    void fits() {
      final photo = tester.renderObject<RenderBox>(
        find.descendant(of: surface, matching: find.byType(Image)).first,
      );
      for (final MapEntry(key: n, value: (x, y, width, height))
          in server.boxes.entries) {
        final middle = photo.localToGlobal(
          Offset(
            (x + width / 2) * photo.size.width,
            (y + height / 2) * photo.size.height,
          ),
        );
        if (!tester.getRect(surface).contains(middle)) continue;
        expect(
          (tester.getCenter(frame(n)) - middle).distance,
          lessThan(.5),
          reason: '$n',
        );
      }
    }

    fits();
    final button = find.byTooltip('Hide faces');
    final photo = tester.getRect(surface);
    await tester.tapAt(photo.topLeft + const Offset(40, 40));
    await tester.pump(const Duration(milliseconds: 60));
    await tester.tapAt(photo.topLeft + const Offset(40, 40));
    await wait(tester);
    expect(find.byTooltip('Reset zoom'), findsOneWidget);
    expect(button, findsOneWidget);
    fits();
    await tester.drag(surface, const Offset(-60, -30));
    await wait(tester);
    fits();
    tester.view.physicalSize = const Size(844, 390);
    await wait(tester);
    fits();
    await tap(tester, find.byTooltip('Reset zoom'));
    fits();
  });

  testWidgets('a_group_gets_its_name_on_all_photos', (tester) async {
    await open(tester);
    await ask(tester, 12);
    expect(find.textContaining('All photos that Stube found'), findsOneWidget);
    await save(tester, ' Lena ');
    expect(find.byType(WhoIsThisDialog), findsNothing);
    expect(find.text('Saved as Lena'), findsOneWidget);
    expect(find.text('Lena'), findsOneWidget);
    final request = server.changes.single;
    expect(sent(request), [
      'PATCH persons/${_uuid(3)}',
      {'name': 'Lena'},
    ]);
    expect(request.headers['if-match'], '"4"');
  });

  testWidgets('a_name_that_exists_offers_that_person', (tester) async {
    await open(tester);
    await ask(tester, 12);
    await save(tester, 'anna');
    expect(
      find.textContaining('There is already somebody called anna'),
      findsOneWidget,
    );
    expect(server.changes, isEmpty);
    await tap(tester, find.widgetWithText(ListTile, 'Anna'));
    await save(tester);
    expect(find.textContaining('This cannot be undone'), findsOneWidget);
    expect(server.changes, isEmpty);
    await tap(tester, find.text('Cancel').last);
    expect(find.byType(WhoIsThisDialog), findsOneWidget);
    expect(server.changes, isEmpty);
    await save(tester);
    await tap(tester, find.text('Make one person'));
    expect(sent(server.changes.single), [
      'POST persons/${_uuid(1)}/merge',
      {
        'sources': [_person(3)],
      },
    ]);
    expect(find.text('Anna'), findsNWidgets(2));
  });

  testWidgets('a_face_of_nobody_becomes_somebody_new', (tester) async {
    await open(tester);
    await ask(tester, 13);
    expect(find.textContaining('Only this face changes'), findsOneWidget);
    expect(find.text('Show photos'), findsNothing);
    server.changing.addAll([0, 0]);
    await save(tester, 'Lena');
    expect(find.text('That did not work. Try again.'), findsOneWidget);
    // It was done, and only the answer is lost.
    server.names[9] = 'Lena';
    await save(tester);
    expect(find.text('Saved as Lena'), findsOneWidget);
    for (final request in server.changes) {
      expect(sent(request), [
        'PUT faces/${_uuid(13)}/person',
        {'person': null, 'name': 'Lena'},
      ]);
    }
    expect({
      for (final request in server.changes) request.headers['idempotency-key'],
    }, hasLength(1));
  });

  testWidgets('a_wrong_name_is_corrected', (tester) async {
    await open(tester);
    await ask(tester, 11);
    expect(find.byType(TextField), findsNothing);
    await tap(tester, find.text('Somebody else'));
    await tap(tester, find.widgetWithText(ListTile, 'Ben'));
    await save(tester);
    expect(sent(server.changes.last).last, {'person': _person(2)});
    expect(find.text('Saved as Ben'), findsOneWidget);

    await ask(tester, 11);
    await tap(tester, find.text('Somebody else'));
    await tap(tester, find.text("Not Ben, I don't know who"));
    expect(sent(server.changes.last).last, {'person': null});
    expect(find.text('No longer shown as Ben'), findsOneWidget);
  });

  testWidgets('a_face_opens_the_photos_of_the_person', (tester) async {
    await open(tester);
    await ask(tester, 11);
    await tap(tester, find.text('Show photos'));
    expect(
      tester.widget<PersonPage>(find.byType(PersonPage)).person.name,
      'Anna',
    );
    await tap(tester, find.byTooltip('Back to the photos'));
    await tester.pump(const Duration(seconds: 1));
    expect(find.byType(PersonPage), findsNothing);
    expect(find.byTooltip('Hide faces'), findsOneWidget);
  });

  testWidgets('the_details_say_who_is_in_the_photo', (tester) async {
    await open(tester);
    await tap(tester, find.byTooltip('Photo info'));
    expect(find.text('In this photo'), findsOneWidget);
    expect(find.widgetWithText(ListTile, 'Anna'), findsOneWidget);
    expect(find.text('2 faces have no name'), findsOneWidget);
    expect(
      find.bySemanticsLabel('Who is this? Face 2 from the left'),
      findsOneWidget,
    );
    await tap(tester, find.widgetWithText(ListTile, 'Who is this?').first);
    await save(tester, 'Lena');
    expect(find.widgetWithText(ListTile, 'Lena'), findsOneWidget);
    expect(find.text('1 face has no name'), findsOneWidget);
  });

  testWidgets('the_keyboard_reaches_the_faces', (tester) async {
    await open(tester);
    await tap(tester, show);
    Focus.of(
      tester.element(
        find.descendant(of: drawn(11), matching: find.byType(Center)),
      ),
    ).requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await wait(tester);
    expect(find.byType(WhoIsThisDialog), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await wait(tester);
    expect(find.byType(WhoIsThisDialog), findsNothing);
    expect(surface, findsOneWidget);
  });

  testWidgets('who_may_not_change_people_is_told_so', (tester) async {
    await open(tester);
    await ask(tester, 11);
    await tap(tester, find.text('Somebody else'));
    server.changing.add(403);
    await save(tester, 'Lena');
    expect(
      find.text("You can't change people in this household."),
      findsOneWidget,
    );
    expect(find.byType(TextField), findsNothing);
    expect(find.text('Somebody else'), findsNothing);
    expect(find.text('Show photos'), findsOneWidget);
  });

  testWidgets('somebody_was_faster', (tester) async {
    await open(tester);
    await ask(tester, 12);
    server.changing.add(412);
    await save(tester, 'Lena');
    expect(
      find.text('This has changed in the meantime. Close this and look again.'),
      findsOneWidget,
    );
  });

  testWidgets('a_name_given_in_the_meantime_is_kept', (tester) async {
    await open(tester);
    for (final known in [false, true]) {
      server.names[3] = null;
      at.value = 2;
      await wait(tester);
      at.value = 1;
      await wait(tester);
      await ask(tester, 12);
      server.names[3] = 'Clara';
      if (known) {
        await tap(tester, find.widgetWithText(ListTile, 'Anna'));
        await save(tester);
        await tap(tester, find.text('Make one person'));
      } else {
        await save(tester, 'Lena');
      }
      expect(server.changes, isEmpty);
      expect(find.textContaining('This has changed'), findsOneWidget);
      await tap(tester, find.text('Cancel'));
      expect(find.text('Clara'), findsOneWidget);
    }
  });

  testWidgets('somebody_joined_in_the_meantime_shows_after_closing', (
    tester,
  ) async {
    await open(tester);
    await ask(tester, 12);
    server.names.remove(3);
    server.faces[12] = 1;
    await save(tester, 'Lena');
    expect(find.textContaining('This has changed'), findsOneWidget);
    await tap(tester, find.text('Cancel'));
    expect(find.text('Anna'), findsNWidgets(2));
  });

  testWidgets('the_question_before_joining_leaves_with_the_photo', (
    tester,
  ) async {
    await open(tester);
    await ask(tester, 12);
    await tap(tester, find.widgetWithText(ListTile, 'Anna'));
    await save(tester);
    expect(find.byType(StubeConfirmDialog), findsOneWidget);
    at.value = 2;
    await wait(tester);
    expect(find.byType(StubeConfirmDialog), findsNothing);
    expect(find.byType(WhoIsThisDialog), findsNothing);
    expect(server.changes, isEmpty);
  });

  testWidgets('a_hidden_person_is_marked', (tester) async {
    server.hidden.add(2);
    await open(tester);
    await ask(tester, 12);
    expect(find.text('Ben'), findsNothing);
    await tester.enterText(find.byType(TextField), 'Be');
    await wait(tester);
    await tester.pump(const Duration(milliseconds: 300));
    await wait(tester);
    expect(
      find.descendant(
        of: find.widgetWithText(ListTile, 'Ben'),
        matching: find.text('Hidden'),
      ),
      findsOneWidget,
    );
  });

  testWidgets('the_faces_come_back_after_a_refusal', (tester) async {
    await open(tester, signInAgain: true);
    server.infoStatus = 401;
    await tap(tester, find.byTooltip('Photo info'));
    expect(show, findsNothing);
    server.infoStatus = 200;
    await tap(tester, find.text('Try again'));
    expect(show, findsOneWidget);
  });

  testWidgets('pages_below_read_again_after_a_change_above', (tester) async {
    await open(tester);
    final corrections = peopleCorrected.value;
    await ask(tester, 11);
    await tap(tester, find.text('Show photos'));
    await tap(tester, find.byTooltip('Back to the photos'));
    await tester.pump(const Duration(seconds: 1));
    await wait(tester);
    expect(peopleCorrected.value, corrections);
    expect(find.byType(PersonPage), findsNothing);

    await ask(tester, 11);
    await tap(tester, find.text('Show photos'));
    final page = tester.widget<PersonPage>(find.byType(PersonPage));
    server.names[1] = 'Lena';
    page.onChanged(page.person);
    await tap(tester, find.byTooltip('Back to the photos'));
    await tester.pump(const Duration(seconds: 1));
    expect(peopleCorrected.value, greaterThan(corrections));
    expect(find.text('Lena'), findsOneWidget);
  });

  testWidgets('no_faces_while_recognition_is_off', (tester) async {
    server.on = false;
    await open(tester);
    expect(show, findsNothing);
    expect(find.byType(FaceFrames), findsNothing);
    expect(
      server.requests.where((request) => request.url.path.endsWith('/faces')),
      isEmpty,
    );
  });

  testWidgets('a_guest_sees_no_faces', (tester) async {
    server.facesStatus = 403;
    await open(tester);
    expect(show, findsNothing);
    expect(surface, findsOneWidget);
    at.value = 2;
    await wait(tester);
    expect(
      server.requests.where((request) => request.url.path.endsWith('/faces')),
      hasLength(1),
    );
  });

  testWidgets('the_faces_leave_with_the_photo', (tester) async {
    await open(tester);
    await ask(tester, 11);
    at.value = 2;
    await wait(tester);
    expect(find.byType(WhoIsThisDialog), findsNothing);
    expect(find.byType(FaceFrames), findsNothing);
    expect(find.text('Anna'), findsNothing);
    at.value = 1;
    await wait(tester);
    await ask(tester, 11);
    active = false;
    ownership.value++;
    await wait(tester);
    expect(find.byType(WhoIsThisDialog), findsNothing);
    expect(find.text('Library'), findsOneWidget);
  });

  testWidgets('a_photo_shared_with_the_member_shows_who_is_in_it', (
    tester,
  ) async {
    await open(tester, viewOnly: true);
    await tap(tester, show);
    expect(find.text('Anna'), findsOneWidget);
  });

  testWidgets('the_buttons_keep_apart_in_large_text', (tester) async {
    useLargeTextPhone(tester);
    await open(
      tester,
      language: StubeLanguage.german,
      motion: true,
      window: null,
    );
    final motion = tester.getRect(
      find.ancestor(
        of: find.text('Bewegung abspielen'),
        matching: find.byWidgetPredicate((widget) => widget is FilledButton),
      ),
    );
    final faces = tester.getRect(
      find.byTooltip('Gesichter zeigen', skipOffstage: false),
    );
    expect(motion.overlaps(faces), isFalse);
    expectReadable(tester);
  });

  for (final language in StubeLanguage.values) {
    testWidgets('all_of_it_is_readable_in_large_text, ${language.name}', (
      tester,
    ) async {
      useLargeTextPhone(tester);
      await open(tester, language: language, window: null);
      final english = language == StubeLanguage.english;
      await tap(tester, find.byTooltip(english ? 'Photo info' : 'Fotoinfos'));
      await tester.ensureVisible(find.text('Anna'));
      await wait(tester);
      expectReadable(tester);
      await tap(tester, find.widgetWithText(ListTile, 'Anna'));
      expectReadable(tester);
      await tap(
        tester,
        find.text(english ? 'Somebody else' : 'Jemand anderes'),
      );
      await tap(
        tester,
        find.descendant(
          of: find.byType(WhoIsThisDialog),
          matching: find.widgetWithText(ListTile, 'Ben'),
        ),
      );
      expectReadable(tester);
      if (!english) {
        for (final word in ['Name of', 'Show', 'Save', 'Cancel', 'Somebody']) {
          expect(find.textContaining(word), findsNothing);
        }
      }
    });
  }
}
