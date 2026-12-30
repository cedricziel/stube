import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_photos/src/photos_album_cover_slot.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/app_fixture.dart';

const _alex = 'stube:core:account:00000000-0000-7000-8000-00000000000a';
const _album = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
final _png = base64.decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

String _id(int n) =>
    'stube:photos:asset:00000000-0000-7000-8000-${'$n'.padLeft(12, '0')}';

Map<String, Object> _item(int n) => {
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id': _id(n),
  'kind': n == 3 ? 'video' : 'photo',
  'taken_local': '2026-07-0${n}T09:30:00',
  'thumb_v': 'v1',
};

http.Response _json(Object body, [int status = 200]) => http.Response(
  jsonEncode(body),
  status,
  headers: {
    'content-type': status == 200
        ? 'application/json'
        : 'application/problem+json',
  },
);

/// One album of two photos and a video; the newest photo is the automatic cover.
class _Server {
  int revision = 4;
  int? chosen;
  String role = 'owner';
  bool shared = false;

  /// Whether the server says whether the cover was chosen.
  bool saysChosen = true;

  /// Answers this many saves with a failure.
  int failures = 0;

  /// The `cover` each save sent, and the revision it was conditional on.
  final saved = <(String?, String?)>[];

  int get _cover => chosen ?? 1;

  /// Holds back every album list once set.
  Completer<void>? listGate;

  Map<String, Object?> _detail() => {
    'created_at': '2026-01-01T00:00:00Z',
    'cover': _id(_cover),
    if (saysChosen) 'cover_chosen': chosen != null,
    'description': '',
    'id': 'stube:photos:album:$_album',
    'owner': _alex,
    'revision': revision,
    'role': role,
    'sort': 'taken_desc',
    'title': 'Hillside',
    'updated_at': '2026-01-01T00:00:00Z',
  };

  late final http.Client client = MockClient((request) async {
    final path = request.url.path;
    if (path == '/api/photos/v1/albums') {
      await listGate?.future;
      final listsShared = request.url.queryParameters['filter'] == 'shared';
      return _json({
        'items': [
          if (listsShared == (role != 'owner'))
            {
              'count': 3,
              'cover': _id(_cover),
              'description': '',
              'id': 'stube:photos:album:$_album',
              'owner': _alex,
              'role': role,
              'shared': shared,
              'title': 'Hillside',
              'updated_at': '2026-01-01T00:00:00Z',
            },
        ],
        'next_cursor': null,
      });
    }
    if (path == '/api/photos/v1/albums/$_album') {
      if (request.method == 'PATCH') {
        if (failures > 0) {
          failures--;
          return _json({
            'type': 'urn:stube:problem:internal',
            'title': 'The server could not save',
            'status': 500,
          }, 500);
        }
        final cover = (jsonDecode(request.body) as Map)['cover'] as String?;
        saved.add((cover, request.headers['if-match']));
        chosen = cover == null ? null : int.parse(cover.split('-').last);
        revision++;
      }
      return _json(_detail());
    }
    if (path.endsWith('/albums/$_album/assets')) {
      return _json({
        'items': [
          for (final n in const [1, 2, 3]) _item(n),
        ],
        'next_cursor': null,
      });
    }
    if (path.contains('/thumbnail/')) return http.Response.bytes(_png, 200);
    return http.Response('', 404);
  });
}

void main() {
  late Directory locks;
  late _Server server;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('album-cover');
    server = _Server();
  });

  tearDown(() async {
    server.client.close();
    await locks.delete(recursive: true);
  });

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.tap(finder);
    await settle(tester);
    await tester.pump(const Duration(seconds: 1));
  }

  Future<void> show(WidgetTester tester, String account) async {
    final session = await albumSession(
      tester,
      accountId: account,
      locks: locks,
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: SignedInScreen(
          session: session,
          httpClient: server.client,
          isSessionActive: (_) => true,
          onAuthenticationFailure: (_) async {},
          onReauthenticate: (_) {},
          onSignOut: (_) async {},
          libraryContentBuilder: (_) => const Text('The Library'),
        ),
      ),
    );
  }

  Future<void> openItem(WidgetTester tester, int n) async {
    await show(tester, _alex);
    await settle(tester);
    await tap(tester, find.text('Albums'));
    if (server.role != 'owner') await tap(tester, find.text('Shared with me'));
    await tester.ensureVisible(find.text('Hillside'));
    await settle(tester);
    await tap(tester, find.text('Hillside'));
    await settle(
      tester,
      done: () => find.byType(StubeMediaTile).evaluate().length == 3,
    );
    await tap(
      tester,
      find.byWidgetPredicate((w) => w is StubeMediaTile && w.item.id == _id(n)),
    );
  }

  Future<void> openSheet(WidgetTester tester) async {
    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Set as album cover'));
  }

  testWidgets('owner_sets_the_open_photo_as_cover', (tester) async {
    server.shared = true;
    await openItem(tester, 2);
    await openSheet(tester);

    expect(find.text('Hillside'), findsOneWidget);
    expect(find.text('Now'), findsOneWidget);
    expect(find.text('After'), findsOneWidget);
    expect(
      find.text('Everyone the album is shared with sees the new cover.'),
      findsOneWidget,
    );
    expect(find.text('Use the newest photo'), findsNothing);
    expect(server.saved, isEmpty);

    await tap(tester, find.text('Set as cover'));
    expect(server.saved, [(_id(2), '"4"')]);
    expect(find.text('After'), findsNothing);
    expect(find.text('Cover changed'), findsOneWidget);
    expect(find.text('Undo'), findsOneWidget);
  });

  testWidgets('the_album_list_shows_the_new_cover_at_once', (tester) async {
    await openItem(tester, 2);
    await openSheet(tester);
    await tap(tester, find.text('Set as cover'));
    // The list is not read again before it is shown.
    server.listGate = Completer<void>();
    await tap(tester, find.byTooltip('Back to album contents'));
    await tap(tester, find.byTooltip('Back to Albums'));

    expect(
      tester
          .widget<PhotosAlbumCoverSlot>(find.byType(PhotosAlbumCoverSlot))
          .item
          .id,
      _id(2).split(':').last,
    );
    server.listGate!.complete();
  });

  testWidgets('the_sheet_leaves_with_the_account', (tester) async {
    await openItem(tester, 2);
    await openSheet(tester);
    expect(find.text('After'), findsOneWidget);

    await show(
      tester,
      'stube:core:account:00000000-0000-7000-8000-00000000000b',
    );
    await settle(tester);
    await tester.pump(const Duration(seconds: 1));

    expect(find.text('After'), findsNothing);
  });

  testWidgets('the_sheet_fits_a_narrow_phone_with_large_text', (tester) async {
    tester.view
      ..physicalSize = const Size(320, 568)
      ..devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    server
      ..shared = true
      ..chosen = 2;
    await openItem(tester, 2);
    await openSheet(tester);
    expect(tester.takeException(), isNull);

    for (final label in ['Cancel', 'This is the cover']) {
      final button = find.ancestor(
        of: find.text(label),
        matching: find.bySubtype<ButtonStyleButton>(),
      );
      await tester.ensureVisible(button);
      expect(tester.getSize(button).height, greaterThanOrEqualTo(48));
    }
  });

  testWidgets('cancel_saves_nothing', (tester) async {
    await openItem(tester, 2);
    await openSheet(tester);
    expect(find.textContaining('Everyone the album'), findsNothing);
    await tap(tester, find.text('Cancel'));
    expect(server.saved, isEmpty);
    expect(find.text('After'), findsNothing);
    expect(find.text('Cover changed'), findsNothing);
  });

  testWidgets('a_video_may_be_the_cover', (tester) async {
    await openItem(tester, 3);
    await openSheet(tester);
    await tap(tester, find.text('Set as cover'));
    expect(server.saved, [(_id(3), '"4"')]);
    expect(find.text('Cover changed'), findsOneWidget);
  });

  testWidgets('undo_after_the_newest_photo_sends_no_photo', (tester) async {
    await openItem(tester, 2);
    await openSheet(tester);
    await tap(tester, find.text('Set as cover'));
    await tap(tester, find.text('Undo'));
    expect(server.saved, [(_id(2), '"4"'), (null, '"5"')]);
  });

  testWidgets('undo_restores_the_photo_chosen_before', (tester) async {
    server.chosen = 3;
    await openItem(tester, 2);
    await openSheet(tester);
    await tap(tester, find.text('Set as cover'));
    await tap(tester, find.text('Undo'));
    expect(server.saved.last, (_id(3), '"5"'));
  });

  testWidgets('a_refused_undo_says_so', (tester) async {
    await openItem(tester, 2);
    await openSheet(tester);
    await tap(tester, find.text('Set as cover'));
    server.failures = 1;
    await tap(tester, find.text('Undo'));
    expect(find.text('Couldn’t change the cover back'), findsOneWidget);
    expect(server.chosen, 2);
  });

  testWidgets('the_chosen_cover_offers_the_newest_photo', (tester) async {
    server.chosen = 2;
    await openItem(tester, 2);
    await openSheet(tester);
    expect(
      tester
          .widget<FilledButton>(
            find.widgetWithText(FilledButton, 'This is the cover'),
          )
          .onPressed,
      isNull,
    );
    await tap(tester, find.text('Use the newest photo'));
    expect(server.saved, [(null, '"4"')]);
    await tap(tester, find.text('Undo'));
    expect(server.saved.last, (_id(2), '"5"'));
  });

  testWidgets('the_automatic_cover_can_be_chosen', (tester) async {
    await openItem(tester, 1);
    await openSheet(tester);
    expect(find.text('This is the cover'), findsNothing);
    await tap(tester, find.text('Set as cover'));
    expect(server.saved, [(_id(1), '"4"')]);
  });

  testWidgets('an_older_server_is_not_guessed_about', (tester) async {
    server
      ..saysChosen = false
      ..chosen = 2;
    await openItem(tester, 2);
    await openSheet(tester);
    expect(find.text('This is the cover'), findsNothing);
    expect(find.text('Use the newest photo'), findsNothing);
    await tap(tester, find.text('Set as cover'));
    expect(find.text('Cover changed'), findsOneWidget);
    expect(find.text('Undo'), findsNothing);
  });

  testWidgets('a_failed_save_stays_in_the_sheet', (tester) async {
    server.failures = 1;
    await openItem(tester, 2);
    await openSheet(tester);
    await tap(tester, find.text('Set as cover'));
    expect(find.text('The server could not save'), findsOneWidget);
    expect(find.text('Cover changed'), findsNothing);
    server.revision = 9;
    await tap(tester, find.text('Try again'));
    expect(server.saved, [(_id(2), '"9"')]);
    expect(find.text('Cover changed'), findsOneWidget);
  });

  testWidgets('a_member_is_not_offered_the_entry', (tester) async {
    server
      ..role = 'viewer'
      ..shared = true;
    await openItem(tester, 2);
    expect(find.text('Set as album cover'), findsNothing);
    expect(find.byTooltip('More actions'), findsNothing);
  });
}
