// The search in German, with "du" and with "Sie": the field, the results with their albums, an
// album opened from them, and why there is nothing to show. None of it is left in English, on a
// small phone with large text too.

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/src/texts/search_words_de.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/bundled_font.dart';
import 'support/german_screen.dart';
import 'support/search_rig.dart';

const _anna = 'stube:core:account:018f0f3e-8b2a-7c11-9a4d-00000000a001';

final _english = RegExp(
  r'\b(search|searching|results?|albums|items?|shared|try|retry|photos|server right|sign|checking|type a|show|retry thumbnail|open|loading)\b',
  caseSensitive: false,
);

String _uuid(int n) => '018f0f3e-8b2a-7c11-9a4d-aaaa0000000$n';

/// Four albums, the last of them shared by Anna, and three photos.
Future<http.Response> _world(http.Request request) async {
  final path = request.url.path;
  Map<String, Object?> album(int n) => {
    'count': n,
    'description': '',
    'id': _uuid(n),
    'owner': n == 1 ? _anna : 'stube:core:account:me',
    'role': n == 1 ? 'viewer' : 'owner',
    'shared': n == 1,
    'title': 'Urlaub $n',
    'updated_at': '2026-01-01T00:00:00Z',
  };
  if (path == '/api/v1/search') {
    if (request.url.queryParameters['type'] != 'photos/album') {
      return searchPage(0, 3);
    }
    return searchJson({
      'facets': <Object?>[],
      'facets_exact': true,
      'items': [
        for (var n = 1; n <= 4; n++)
          {
            'deep_link': '/photos/album/${_uuid(n)}',
            'icon': 'photos',
            'id': 'stube:photos:album:${_uuid(n)}',
            'score': 1.0,
            'snippet': '',
            'title': 'Urlaub $n',
            'type': 'photos/album',
            'updated_at': '2026-01-01T00:00:00Z',
          },
      ],
    });
  }
  if (path == '/api/photos/v1/albums') {
    final shared = request.url.queryParameters['filter'] == 'shared';
    return searchJson({
      'items': [
        for (var n = 1; n <= 4; n++)
          if (shared == (n == 1)) album(n),
      ],
    });
  }
  if (path == '/api/v1/household/members') {
    return searchJson({
      'items': [
        {
          'id': _anna,
          'username': 'anna',
          'display_name': 'Anna',
          'email': null,
          'role': 'member',
        },
      ],
    });
  }
  if (path.endsWith('/assets')) return searchJson({'items': <Object?>[]});
  if (path.startsWith('/api/photos/v1/albums/')) {
    return searchJson({
      ...album(1),
      'revision': 1,
      'sort': 'taken_desc',
      'created_at': '2026-01-01T00:00:00Z',
    });
  }
  return searchProblem(404, 'not-found');
}

void main() {
  setUpAll(loadBundledFont);

  for (final (language, scale) in [
    (StubeLanguage.german, 1.0),
    (StubeLanguage.germanFormal, 2.0),
  ]) {
    final formal = language == StubeLanguage.germanFormal;
    String say(String informal, String polite) => formal ? polite : informal;

    Future<SearchRig> open(WidgetTester tester, {bool albums = false}) async {
      final rig = await SearchRig.open(tester);
      addTearDown(() => tester.runAsync(rig.dispose));
      await rig.pump(
        albums: albums,
        size: const Size(320, 640),
        textScale: scale,
        language: language,
      );
      return rig;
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
      ]);
      expect(tester.takeException(), isNull);
    }

    testWidgets('photos_that_are_still_read_in_${language.name}', (
      tester,
    ) async {
      final rig = await open(tester);
      final line = GermanSearchWords(formal: formal).stillReading;
      rig.status = (_) async => searchStatus(reading: true);
      await rig.submit('Hund');
      expect(find.text(line), findsOneWidget);
      checkScreen(tester);

      rig.answer = (request) async => request.url.path == '/api/v1/search'
          ? searchPage(0, 0)
          : searchModules(photosEnabled: true);
      await rig.submit('Katze');
      expect(find.text(line), findsOneWidget);
      checkScreen(tester);
    });

    testWidgets('the_search_is_in_${language.name}', (tester) async {
      final rig = await open(tester, albums: true);
      rig
        ..publish(
          searchConfirmed(
            rig.identity,
            sources: const ['photos/asset', 'photos/album'],
          ),
        )
        ..answer = _world;
      await tester.pump();
      expect(find.text('Suche'), findsOneWidget);
      expect(find.text('Fotos suchen'), findsOneWidget);
      expect(
        find.text(say('Durchsuche deine Fotos', 'Durchsuchen Sie Ihre Fotos')),
        findsOneWidget,
      );
      checkScreen(tester);

      await rig.submit('urlaub');
      expect(find.text('Ergebnisse für „urlaub“'), findsOneWidget);
      expect(find.text('Alben'), findsOneWidget);
      expect(find.text('1 Objekt · Geteilt von Anna'), findsOneWidget);
      checkScreen(tester);
      final all = find.text('Alle Alben anzeigen (4)');
      await tester.scrollUntilVisible(
        all,
        60,
        scrollable: find
            .descendant(
              of: find.byType(StubeMediaGrid),
              matching: find.byType(Scrollable),
            )
            .first,
      );
      expect(all, findsOneWidget);
    });

    testWidgets('an_album_opened_from_the_search_is_in_${language.name}', (
      tester,
    ) async {
      final rig = await open(tester, albums: true);
      rig
        ..publish(
          searchConfirmed(
            rig.identity,
            sources: const ['photos/asset', 'photos/album'],
          ),
        )
        ..answer = _world;
      await rig.submit('urlaub');
      await tester.tap(find.byType(PhotosAlbumRow).first);
      await rig.settle();
      await tester.pumpAndSettle();
      expect(find.byTooltip('Zurück zu den Suchergebnissen'), findsOneWidget);
      expect(find.text('Keine Fotos in diesem Album'), findsOneWidget);
      checkScreen(tester);
    });

    testWidgets('a_search_that_shows_nothing_is_in_${language.name}', (
      tester,
    ) async {
      final rig = await open(tester);
      Future<void> search(String text, http.Response? answer, String says) {
        rig.answer = (request) async =>
            request.url.path == '/api/v1/household/modules'
            ? searchModules(photosEnabled: true)
            : answer ?? (throw http.ClientException('offline'));
        return rig.submit(text).then((_) {
          expect(find.text(says), findsOneWidget);
          checkScreen(tester);
        });
      }

      await search(
        'zebra',
        searchPage(0, 0),
        'In diesen Suchergebnissen sind keine Fotos.',
      );
      await search(
        'ze',
        searchPage(0, 0),
        say(
          'Versuche es mit einem ganzen Wort oder mindestens drei Buchstaben.',
          'Versuchen Sie es mit einem ganzen Wort oder mindestens drei Buchstaben.',
        ),
      );
      await search('see', null, 'Die Suche ist nicht verfügbar');
    });

    testWidgets('a_pause_ends_at_a_24_hour_time_in_${language.name}', (
      tester,
    ) async {
      // The rig's phone is set to 12 hours; German writes "14:05 Uhr" all the same.
      final rig = await open(tester);
      rig.publish(
        DiscoverySnapshot(
          identity: rig.identity,
          generation: 1,
          status: DiscoveryStatus.failed,
          retryAt: DateTime.now().add(const Duration(minutes: 10)),
        ),
      );
      await tester.pump();
      final time = find.textContaining(' Uhr noch einmal');
      expect(time, findsOneWidget);
      expect(
        tester.widget<Text>(time).data,
        matches(RegExp(r'nach \d\d:\d\d Uhr noch einmal')),
      );
    });

    testWidgets('a_search_that_is_off_is_in_${language.name}', (tester) async {
      final rig = await open(tester);
      rig.publish(searchConfirmed(rig.identity, sources: const []));
      await tester.pump();
      expect(
        find.text('Die Suche ist auf diesem Server gerade nicht verfügbar'),
        findsOneWidget,
      );
      checkScreen(tester);

      rig.publish(
        DiscoverySnapshot(
          identity: rig.identity,
          generation: 2,
          status: DiscoveryStatus.failed,
        ),
      );
      await tester.pump();
      expect(
        find.text('Es ließ sich nicht prüfen, ob die Suche verfügbar ist'),
        findsOneWidget,
      );
      expect(find.text('Noch einmal versuchen'), findsOneWidget);
      checkScreen(tester);
    });

    test('every_other_text_of_the_search_is_in_${language.name}', () {
      final says = GermanSearchWords(formal: formal);
      check([
        says.checking,
        says.offWhileChecking,
        says.offHere,
        says.offForNow,
        says.checkingAgain,
        says.tryAfter('14:30'),
        says.signInAgain,
        says.staysSignedIn,
        says.searching,
        says.updating,
        says.loadingMore,
        says.noMore,
        says.newSearch,
        says.failed,
      ]);
    });
  }
}
