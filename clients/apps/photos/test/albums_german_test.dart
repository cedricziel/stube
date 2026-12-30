// The albums in German, with "du" and with "Sie": the list, making one, the albums of people who
// left, and adding photos to an own and to a shared album. None of it is left in English, on a
// small phone with large text too.

import 'dart:convert';
import 'dart:io';

import 'package:flutter/gestures.dart' show kSecondaryButton;
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/src/album_add.dart';
import 'package:stube_photos/src/texts/album_words_de.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/app_fixture.dart';
import 'support/bundled_font.dart';
import 'support/german_screen.dart';

const _bea = 'stube:core:account:00000000-0000-7000-8000-00000000000b';
const _alex = 'stube:core:account:00000000-0000-7000-8000-00000000000a';
const _photo = 'stube:photos:asset:00000000-0000-7000-8000-000000000001';

final _english = RegExp(
  r'\b(albums?|items?|shared?|by|open|add|adding|edit|leave|sort|name:|recent|search|cancel|create|creating|delete|save|description|retry|photos|everyone|people|person sees|household)\b',
);

http.Response _json(Object body, [int status = 200]) => http.Response(
  jsonEncode(body),
  status,
  headers: {
    'content-type': status < 400
        ? 'application/json'
        : 'application/problem+json',
  },
);

Map<String, Object?> _album(int n, String title, {bool own = true}) => {
  'count': n,
  'description': '',
  'id': 'stube:photos:album:00000000-0000-7000-8000-00000000000$n',
  'owner': own ? _bea : _alex,
  'role': own ? 'owner' : 'contributor',
  'shared': !own,
  'never_opened': !own,
  'title': title,
  'updated_at': '2026-01-01T00:00:00Z',
};

/// Bea has two albums, Alex shares one with her, and somebody who left shared another one.
http.Client _server() => MockClient((request) async {
  final path = request.url.path;
  if (path.endsWith('/albums/left-behind')) {
    return _json({
      'items': [
        {
          'id': 'stube:photos:album:00000000-0000-7000-8000-000000000009',
          'title': 'Sommer',
          'left_by': 'stube:core:account:gone',
          'everyone_in_household': false,
          'people': 2,
        },
      ],
      'next_cursor': null,
    });
  }
  if (path == '/api/v1/household/members') {
    return _json({
      'items': [
        for (final (id, name) in [(_alex, 'Alex'), (_bea, 'Bea')])
          {
            'id': id,
            'username': name.toLowerCase(),
            'display_name': name,
            'email': null,
            'role': 'member',
          },
      ],
      'next_cursor': null,
    });
  }
  if (path.endsWith('/assets') && request.method == 'POST') {
    return _json({
      'added': [_photo],
      'skipped': <Object>[],
    });
  }
  if (path == '/api/photos/v1/albums' && request.method == 'GET') {
    return _json({
      'items': [
        if (request.url.queryParameters['filter'] == 'shared')
          _album(3, 'Garten', own: false)
        else ...[
          _album(1, 'Hof'),
          _album(2, 'Urlaub'),
        ],
      ],
      'next_cursor': null,
    });
  }
  if (path.contains('/albums/')) {
    return _json({
      ..._album(3, 'Garten', own: false),
      'revision': 1,
      'sort': 'taken_desc',
      'created_at': '2026-01-01T00:00:00Z',
      'audience': {
        'everyone': false,
        'accounts': [_alex],
      },
    });
  }
  return _json({
    'type': 'urn:stube:problem:unavailable',
    'title': 'Not now',
    'status': 503,
  }, 503);
});

void main() {
  late Directory locks;

  setUpAll(loadBundledFont);
  setUp(
    () async => locks = await Directory.systemTemp.createTemp('albums-german'),
  );
  tearDown(() => locks.delete(recursive: true));

  for (final (language, scale) in [
    (StubeLanguage.german, 1.0),
    (StubeLanguage.germanFormal, 2.0),
  ]) {
    final formal = language == StubeLanguage.germanFormal;

    Future<void> open(WidgetTester tester, {List<String>? add}) async {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final session = await albumSession(
        tester,
        accountId: _bea,
        locks: locks,
        household: 'stube:identity:household:home',
      );
      final client = _server();
      addTearDown(client.close);
      final section = OwnerAlbumsSection(
        session: session,
        httpClient: client,
        isSessionActive: (_) => true,
        onAuthenticationFailure: (_) async {},
        retryDeadline: (_) => null,
        onRetryAfter: (_, _) {},
        addAssetIds: add,
        fillsPage: add == null,
      );
      await tester.pumpWidget(
        StubeLanguageScope(
          language: language,
          chosen: language,
          child: MaterialApp(
            theme: StubeTheme.light(),
            home: StubeTranslated(
              child: Scaffold(
                body: add == null
                    ? section
                    : SingleChildScrollView(child: section),
              ),
            ),
          ),
        ),
      );
      await settle(tester);
      await settle(tester);
    }

    Future<void> tap(WidgetTester tester, Finder target) async {
      await tester.ensureVisible(target);
      await tester.pump();
      await tester.tap(target);
      await tester.pump(const Duration(milliseconds: 400));
      await settle(tester);
      await tester.pump(const Duration(milliseconds: 400));
    }

    void check(Iterable<String?> texts) {
      expect(texts, isNotEmpty);
      for (final text in texts.nonNulls) {
        expect(text, isNot(matches(_english)));
        if (formal) expect(isInformalOrEnglish(text), isFalse, reason: text);
      }
    }

    void checkScreen(WidgetTester tester) {
      check([
        ...textsOnScreen(tester),
        for (final tip in tester.widgetList<Tooltip>(find.byType(Tooltip)))
          tip.message,
        for (final text in tester.widgetList<Text>(find.byType(Text)))
          text.semanticsLabel,
      ]);
      expect(tester.takeException(), isNull);
    }

    testWidgets('the_albums_are_in_${language.name}', (tester) async {
      await open(tester);
      expect(find.text(formal ? 'Ihre Alben' : 'Deine Alben'), findsOneWidget);
      expect(find.text('2 Objekte'), findsOneWidget);
      expect(find.text('Neueste zuerst'), findsOneWidget);
      checkScreen(tester);

      // The menu of one album.
      await tester.ensureVisible(find.byType(PhotosAlbumCard).first);
      await tester.tap(
        find.byType(PhotosAlbumCard).first,
        buttons: kSecondaryButton,
      );
      await tester.pumpAndSettle();
      expect(find.text('Album teilen'), findsOneWidget);
      checkScreen(tester);
      await tester.tapAt(Offset.zero);
      await tester.pumpAndSettle();

      await tap(tester, find.text('Mit mir geteilt'));
      expect(find.text('Geteilt von Alex · 3 Objekte'), findsOneWidget);
      expect(find.text('Neu'), findsOneWidget);
      checkScreen(tester);
    });

    testWidgets('making_an_album_is_in_${language.name}', (tester) async {
      await open(tester);
      await tap(tester, find.text('Neues Album'));
      expect(find.text('Name des Albums'), findsOneWidget);
      expect(find.byTooltip('Zurück zu den Alben'), findsOneWidget);
      checkScreen(tester);

      await tester.enterText(find.byType(TextField).first, 'Fest');
      await tester.pump();
      await tap(tester, find.text('Erstellen'));
      expect(
        find.text('Das ging nicht. Der Server meldet: „Not now“'),
        findsOneWidget,
      );
      expect(find.text('Noch einmal versuchen'), findsOneWidget);
    });

    testWidgets('albums_left_behind_are_in_${language.name}', (tester) async {
      await open(tester);
      await tap(tester, find.text('Zurückgelassene Alben (1)'));
      expect(
        find.text('Jemand, der nicht mehr dabei ist · 2 Personen sehen es'),
        findsOneWidget,
      );
      await tap(tester, find.text('Löschen'));
      expect(find.text('Album löschen'), findsOneWidget);
      checkScreen(tester);
    });

    testWidgets('adding_to_an_album_is_in_${language.name}', (tester) async {
      await open(tester, add: [_photo]);
      checkScreen(tester);
      await tap(tester, find.text('Hinzufügen').first);
      expect(find.text('Zu „Hof“ hinzugefügt'), findsOneWidget);

      // Others see the shared album, so it asks first.
      await tap(tester, find.text('Hinzufügen').last);
      expect(find.byType(AlbumAddConfirm), findsOneWidget);
      expect(find.text('1 Foto zu „Garten“ hinzufügen?'), findsOneWidget);
      expect(find.text('Alex kann dieses Album sehen.'), findsOneWidget);
      checkScreen(tester);
    });

    test('every_other_text_of_the_albums_is_in_${language.name}', () {
      final says = GermanAlbumWords(formal: formal);
      const added = AlbumAddResult.added;
      const there = AlbumAddResult.alreadyPresent;
      const missing = AlbumAddResult.unavailable;
      check([
        says.loading,
        says.refreshing,
        says.loadingMore,
        says.loadMore,
        says.notLoaded,
        says.opening,
        says.showAlbums,
        says.tryLater,
        says.signInToView,
        says.signInAgain,
        says.showRecentFirst,
        says.sortByName,
        says.matchesOf(1),
        says.matchesOf(50),
        says.noMatch,
        says.nothingShared,
        says.nothingSharedMeaning,
        says.noAlbums,
        says.noAlbumsMeaning,
        says.review,
        for (final people in [
          <String>[],
          ['Alex'],
          ['Alex', 'Bea'],
          ['Alex', 'Bea', 'Cam'],
          ['Alex', 'Bea', 'Cam', 'Dana'],
        ]) ...[
          says.sharedWith(null, people),
          says.whoSees((everyone: false, accounts: const []), people),
        ],
        says.whoSees((everyone: true, accounts: const []), const []),
        for (final count in [1, 3]) ...[
          says.creatingFor(count),
          says.adding(count),
          says.createdWithout('Fest', count),
          says.addCount(count, video: true),
          says.notAdded(null, count, video: true),
        ],
        says.loadingAlbum,
        says.deletingAlbum,
        says.savingAlbum,
        says.nameLimit,
        says.descriptionLimit,
        says.photoOrder,
        says.newestFirst,
        says.oldestFirst,
        says.addedFirst,
        says.deleteQuestion('Fest'),
        says.createAndAdd,
        says.backToAlbum,
        says.creationUnknown,
        says.changedElsewhere,
        says.notUpdated,
        says.notDeleted,
        for (final result in [
          [there],
          [missing],
          [added, added],
          [added, there],
          [added, missing],
          [missing, missing],
        ])
          says.added(result, 'Fest', video: false),
        says.sharedNotLoaded,
        says.checkingAudience,
        says.audienceNotRead,
        says.mayNotAdd,
        says.ownerMayShare(null),
        says.originalsSayWhere(video: true),
        says.noneLeftBehind,
        says.seenBy(1, everyone: false),
        says.seenBy(0, everyone: true),
        says.deletingLeftBehind,
        says.deleted('Fest'),
      ]);
    });
  }
}
