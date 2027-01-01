// The page of one album in German, with "du" and with "Sie": its photos, choosing and removing
// some, its cover, leaving it, and the suggestion of an assistant. None of it is left in English,
// on a small phone with large text too.

import 'dart:convert';
import 'dart:io';

import 'package:flutter/gestures.dart' show kSecondaryButton;
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/src/album_suggestion_review.dart';
import 'package:stube_photos/src/texts/album_page_words.dart';
import 'package:stube_photos/src/texts/album_page_words_de.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/app_fixture.dart';
import 'support/bundled_font.dart';
import 'support/german_screen.dart';

const _bea = 'stube:core:account:00000000-0000-7000-8000-00000000000b';
const _alex = 'stube:core:account:00000000-0000-7000-8000-00000000000a';
const _png =
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
    '60e6kgAAAABJRU5ErkJggg==';

final _english = RegExp(
  r'\b(album contents|items?|shared?|by|open|add|added|edit|leave|leaving|select|remove|removed|cancel|undo|cover changed|set as|show|more|less|photos?|favourites?|video,|retry|everyone|household|suggestion|account)\b',
  caseSensitive: false,
);

String _asset(int n) =>
    'stube:photos:asset:00000000-0000-7000-8000-00000000000$n';

http.Response _json(Object body, [int status = 200]) => http.Response(
  jsonEncode(body),
  status,
  headers: {
    'content-type': status < 400
        ? 'application/json'
        : 'application/problem+json',
  },
);

http.Response _page(List<Object?> items) =>
    _json({'items': items, 'next_cursor': null});

/// Bea's album "Hof", which Alex sees, and Alex's album "Garten", which Bea adds to.
class _Server {
  /// Photos the server keeps in the album.
  final kept = <String>{};
  bool contentsFail = false;
  bool unreachable = false;
  bool leavingFails = false;
  int revision = 1;

  final assets = [for (var n = 1; n <= 4; n++) _asset(n)];

  Map<String, Object?> _album({required bool own}) => {
    'count': 4,
    'cover': _asset(1),
    'cover_chosen': false,
    'description': own
        ? 'Der Hof im Sommer, mit dem neuen Zaun, den Hühnern, dem alten Brunnen, dem Apfelbaum und allen, die beim Aufräumen geholfen haben.'
        : '',
    'id':
        'stube:photos:album:00000000-0000-7000-8000-00000000000${own ? 1 : 3}',
    'owner': own ? _bea : _alex,
    'role': own ? 'owner' : 'contributor',
    'shared': true,
    'title': own ? 'Hof' : 'Garten',
    'updated_at': '2026-01-01T00:00:00Z',
  };

  late final http.Client client = MockClient((request) async {
    final path = request.url.path;
    if (path.contains('/thumbnail/')) {
      return http.Response.bytes(base64Decode(_png), 200);
    }
    if (path == '/api/v1/household/members') {
      return _page([
        for (final (id, name) in [(_alex, 'Alex'), (_bea, 'Bea')])
          {
            'id': id,
            'username': name.toLowerCase(),
            'display_name': name,
            'email': null,
            'role': 'member',
          },
      ]);
    }
    if (path.startsWith('/api/v1/shares')) {
      if (request.method == 'DELETE') {
        return leavingFails
            ? _json({
                'type': 'urn:stube:problem:other',
                'title': 'Not now',
                'status': 409,
              }, 409)
            : http.Response('', 204);
      }
      return _page([
        {
          'id': 'stube:core:share:1',
          'object': {
            'id': 'stube:photos:album:00000000-0000-7000-8000-000000000003',
            'type': 'photos/album',
            'title': 'Garten',
            'icon': 'album',
            'updated_at': '2026-01-01T00:00:00Z',
            'deep_link': '/photos/albums/x',
          },
          'subject': _bea,
          'role': 'contributor',
          'created_at': '2026-01-01T00:00:00Z',
        },
      ]);
    }
    if (path.endsWith('/album-handoff')) {
      return _json({
        'album': 'stube:photos:album:00000000-0000-7000-8000-000000000001',
        'expires_at': DateTime.now()
            .add(const Duration(minutes: 5))
            .toUtc()
            .toIso8601String(),
      });
    }
    if (path == '/api/photos/v1/albums') {
      final shared = request.url.queryParameters['filter'] == 'shared';
      return _page([_album(own: !shared)]);
    }
    if (path.endsWith('/assets/remove')) {
      final ids = [
        for (final id in (jsonDecode(request.body) as Map)['assets'] as List)
          id as String,
      ];
      assets.removeWhere((id) => ids.contains(id) && !kept.contains(id));
      return _json({
        'removed': [
          for (final id in ids)
            if (!kept.contains(id)) id,
        ],
        'skipped': [
          for (final id in ids)
            if (kept.contains(id)) {'id': id, 'reason': 'not-found'},
        ],
      });
    }
    if (path.endsWith('/assets')) {
      if (unreachable) throw http.ClientException('no route');
      if (contentsFail) return http.Response('[]', 200);
      return _page([
        for (final id in assets)
          {
            'archived': false,
            'favourite': id == _asset(2),
            'has_motion': false,
            'id': id,
            'kind': id == _asset(4) ? 'video' : 'photo',
            'taken_local': '2026-07-0${id[id.length - 1]}T12:00:00',
            'thumb_v': 'v1',
            'added_by': id == _asset(3) ? _alex : _bea,
          },
      ]);
    }
    if (path.contains('/albums/')) {
      if (request.method == 'PATCH') revision++;
      return _json({
        ..._album(own: !path.endsWith('3')),
        'revision': revision,
        'sort': 'taken_desc',
        'created_at': '2026-01-01T00:00:00Z',
        'audience': {
          'everyone': false,
          'accounts': [_alex],
        },
      });
    }
    return http.Response('', 404);
  });
}

void main() {
  late Directory locks;
  late _Server server;

  setUpAll(loadBundledFont);
  setUp(() async {
    locks = await Directory.systemTemp.createTemp('album-page-german');
    server = _Server();
  });
  tearDown(() async {
    server.client.close();
    await locks.delete(recursive: true);
  });

  test('the_line_for_an_album_nobody_else_sees', () {
    expect(
      const EnglishAlbumPageWords().onlyYou,
      'Only you can see this album',
    );
    expect(
      GermanAlbumPageWords(formal: false).onlyYou,
      'Nur du kannst dieses Album sehen',
    );
    expect(
      GermanAlbumPageWords(formal: true).onlyYou,
      'Nur Sie können dieses Album sehen',
    );
  });

  for (final (language, scale) in [
    (StubeLanguage.german, 1.0),
    (StubeLanguage.germanFormal, 2.0),
  ]) {
    final formal = language == StubeLanguage.germanFormal;
    String say(String informal, String polite) => formal ? polite : informal;

    Future<void> show(
      WidgetTester tester,
      Widget Function(AccountSession session) page,
    ) async {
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
      await tester.pumpWidget(
        StubeLanguageScope(
          language: language,
          chosen: language,
          child: MaterialApp(
            theme: StubeTheme.light(),
            home: StubeTranslated(child: Scaffold(body: page(session))),
          ),
        ),
      );
      await settle(tester);
      await settle(tester);
    }

    // To the middle: at the top a tile would lie under the pinned bar.
    Future<void> reveal(WidgetTester tester, Finder target) =>
        Scrollable.ensureVisible(tester.element(target), alignment: 0.5);

    Future<void> tap(WidgetTester tester, Finder target) async {
      await reveal(tester, target);
      await tester.pump();
      await tester.tap(target);
      await tester.pump(const Duration(milliseconds: 400));
      await settle(tester);
      await tester.pump(const Duration(seconds: 1));
      await settle(tester);
    }

    Future<void> openAlbum(WidgetTester tester, {bool own = true}) async {
      await show(
        tester,
        (session) => OwnerAlbumsSection(
          session: session,
          httpClient: server.client,
          isSessionActive: (_) => true,
          onAuthenticationFailure: (_) async {},
          retryDeadline: (_) => null,
          onRetryAfter: (_, _) {},
          fillsPage: true,
        ),
      );
      if (!own) await tap(tester, find.text('Mit mir geteilt'));
      await tap(tester, find.byType(PhotosAlbumCard).first);
    }

    void check(Iterable<String?> texts) {
      expect(texts, isNotEmpty);
      for (final shown in texts.nonNulls) {
        // Ids are no words, and this one is German.
        final text = shown.replaceAll(RegExp(r'stube:\S+|Pop-up-Menü'), '');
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
        for (final node in tester.widgetList<Semantics>(find.byType(Semantics)))
          node.properties.label,
      ]);
      expect(tester.takeException(), isNull);
    }

    Finder tile(int n) => find.byWidgetPredicate(
      (w) => w is StubeMediaTile && w.item.id == _asset(n),
    );

    testWidgets('an_album_is_in_${language.name}', (tester) async {
      await openAlbum(tester);
      expect(
        find.text('1.–4. Juli 2026 · 4 Objekte · Geteilt'),
        findsOneWidget,
      );
      expect(
        find.bySemanticsLabel(
          RegExp(r'^Foto 1, Mittwoch, 1\. Juli 2026 · 12:00'),
        ),
        findsOneWidget,
      );
      expect(find.text('Mit Alex geteilt'), findsOneWidget);
      expect(find.byTooltip('Album „Hof“ teilen'), findsOneWidget);
      checkScreen(tester);

      await tap(tester, find.text('Mehr'));
      expect(find.text('Weniger'), findsOneWidget);
      checkScreen(tester);

      await tap(tester, find.byTooltip('Weitere Aktionen'));
      expect(find.text('Album „Hof“ bearbeiten'), findsOneWidget);
      checkScreen(tester);
      await tap(tester, find.text('Nur Favoriten anzeigen'));
      // Below the cover and the whole description on this phone.
      await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -400));
      await tester.pumpAndSettle();
      expect(find.byType(StubeMediaTile), findsOneWidget);
    });

    testWidgets('removing_photos_is_in_${language.name}', (tester) async {
      server.kept.add(_asset(2));
      await openAlbum(tester);
      await reveal(tester, tile(1));
      await tester.pump();
      await tester.tap(tile(1), buttons: kSecondaryButton);
      await tester.pumpAndSettle();
      checkScreen(tester);
      await tap(tester, find.text('Auswählen'));
      await tap(tester, tile(2));
      expect(find.text('2 ausgewählt'), findsOneWidget);
      checkScreen(tester);

      if (find.text('Entfernen').evaluate().isEmpty) {
        await tap(tester, find.text('Mehr').last);
        await tap(tester, find.text('Aus Album entfernen'));
      } else {
        await tap(tester, find.text('Entfernen'));
      }
      expect(
        find.text(
          '2 Fotos aus „Hof“ entfernen? Die Fotos bleiben in ${say('deiner', 'Ihrer')} Mediathek.',
        ),
        findsOneWidget,
      );
      checkScreen(tester);
      await tap(tester, find.text('Entfernen'));
      // It stands above the photos.
      await tester.drag(find.byType(StubeMediaGrid), const Offset(0, 900));
      await tester.pumpAndSettle();
      expect(
        find.text('1 Foto aus „Hof“ entfernt. 1 ließ sich nicht entfernen.'),
        findsOneWidget,
      );
      checkScreen(tester);
    });

    testWidgets('the_cover_of_an_album_is_in_${language.name}', (tester) async {
      await openAlbum(tester);
      await tap(tester, tile(2));
      await tap(tester, find.byTooltip('Weitere Aktionen'));
      await tap(tester, find.text('Als Albumcover verwenden'));
      expect(find.text('Danach'), findsOneWidget);
      checkScreen(tester);
      await tap(tester, find.text('Als Cover verwenden'));
      expect(find.text('Cover geändert'), findsOneWidget);
      expect(find.text('Rückgängig'), findsOneWidget);
      expect(find.bySemanticsLabel('Erledigt: Cover geändert'), findsOneWidget);
    });

    testWidgets('leaving_an_album_is_in_${language.name}', (tester) async {
      server.leavingFails = true;
      await openAlbum(tester, own: false);
      expect(find.text('Geteilt von Alex'), findsOneWidget);
      checkScreen(tester);
      await tap(tester, find.byTooltip('Weitere Aktionen'));
      await tap(tester, find.text('Album verlassen'));
      expect(
        find.text(
          say(
            '„Garten“ verlassen? Danach siehst du es nicht mehr. Die 3 Objekte, die du hinzugefügt hast, sehen andere erst wieder, wenn das Album noch einmal mit dir geteilt wird.',
            '„Garten“ verlassen? Danach sehen Sie es nicht mehr. Die 3 Objekte, die Sie hinzugefügt haben, sehen andere erst wieder, wenn das Album noch einmal mit Ihnen geteilt wird.',
          ),
        ),
        findsOneWidget,
      );
      checkScreen(tester);
      await tap(tester, find.text('Verlassen'));
      expect(
        find.text('Das ging nicht. Der Server meldet: „Not now“'),
        findsOneWidget,
      );
    });

    testWidgets('an_album_that_cannot_be_read_is_in_${language.name}', (
      tester,
    ) async {
      server.contentsFail = true;
      await openAlbum(tester);
      expect(
        find.text('Die Fotos konnten nicht geladen werden'),
        findsOneWidget,
      );
      // With the reason, and a way to ask again.
      expect(
        find.text(
          say(
            'Versuche es gleich noch einmal.',
            'Versuchen Sie es gleich noch einmal.',
          ),
        ),
        findsOneWidget,
      );
      expect(find.text('Noch einmal versuchen'), findsOneWidget);
      checkScreen(tester);
    });

    testWidgets('an_album_with_no_answer_says_why_in_${language.name}', (
      tester,
    ) async {
      server.unreachable = true;
      await openAlbum(tester);
      expect(
        find.text(
          say(
            'Prüfe deine Verbindung und versuche es noch einmal.',
            'Prüfen Sie Ihre Verbindung und versuchen Sie es noch einmal.',
          ),
        ),
        findsOneWidget,
      );
      checkScreen(tester);
    });

    testWidgets('the_suggestion_of_an_album_is_in_${language.name}', (
      tester,
    ) async {
      var active = true;
      Widget page(AccountSession session) => AlbumSuggestionReview(
        session: session,
        httpClient: server.client,
        active: (_) => active,
        cancel: () {},
        open: (_) {},
      );
      await show(tester, page);
      expect(find.text('Album prüfen'), findsOneWidget);
      expect(find.text('Album öffnen'), findsOneWidget);
      expect(find.text('Konto\nBea'), findsOneWidget);
      checkScreen(tester);

      active = false;
      await show(tester, page);
      expect(find.text('Vorschlag nicht verfügbar'), findsOneWidget);
      checkScreen(tester);
    });

    test('every_other_text_of_an_album_is_in_${language.name}', () {
      final says = GermanAlbumPageWords(formal: formal);
      const changed = StubeProblem(
        type: 'urn:stube:problem:precondition-failed',
        title: 'Changed',
        status: 412,
      );
      check([
        says.loading,
        says.refreshing,
        says.loadingMore,
        says.loadMore,
        says.refresh,
        says.checkingAccess,
        says.selectPhotos,
        says.showAll,
        says.noFavourites,
        says.noFavouritesMeaning,
        says.empty,
        for (final yes in [true, false]) ...[
          says.emptyMeaning(mayAdd: yes),
          says.onlyOwn(owned: yes, shares: true),
          says.onlyOwn(owned: yes, shares: false),
          for (final count in [1, 3])
            for (final video in [true, false])
              says.removeQuestion(count, 'Hof', video: video, own: yes),
        ],
        says.notShared,
        says.onlyYou,
        says.gone,
        says.removed('Hof'),
        says.removedCount(3, 'Hof', video: true, kept: 2),
        says.notRemoved(null),
        says.useNewest,
        says.isCover,
        says.coverNotRestored,
        says.coverNotSet(null),
        says.coverNotSet(changed),
        says.cannotLeave('Hof'),
        says.notLeft(null),
        says.checkingShares,
        says.leaving,
        says.leaveQuestion('Hof', stays: true, forGood: false, own: null),
        for (final own in [
          null,
          (count: 0, video: false, complete: false),
          (count: 1, video: false, complete: false),
          (count: 1, video: true, complete: true),
          (count: 3, video: false, complete: true),
        ])
          says.leaveQuestion('Hof', stays: false, forGood: true, own: own),
        says.checkingSuggestion,
        says.household,
      ]);
    });
  }
}
