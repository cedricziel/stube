// Sharing an album in German, with "du" and with "Sie": who sees it, what they may do, giving and
// ending access, and what the backup adds. None of it is left in English, on a small phone with
// large text too.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/src/texts/album_share_words_de.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/app_fixture.dart';
import 'support/bundled_font.dart';
import 'support/german_screen.dart';

const _album = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
const _alex = 'stube:core:account:00000000-0000-7000-8000-00000000000a';
const _bea = 'stube:core:account:00000000-0000-7000-8000-00000000000b';
const _household = 'stube:core:household:00000000-0000-7000-8000-0000000000ff';

final _english = RegExp(
  r'\b(can|people|person|share|sharing|shared|everyone|everybody|household|remove|removed|access|add|view|photos|cancel|stop|retry|guests|others|who|backup|someone)\b',
  caseSensitive: false,
);

class _Shares implements AlbumSharing {
  final list = <AlbumShare>[];
  RoleChange? answer;
  Object? failure;

  @override
  Future<SharedAlbumFacts> album(String album) async =>
      (notShown: 1, offersAdding: true);

  @override
  Future<List<AlbumShare>> shares(String album) async => [...list];

  @override
  Future<void> share(
    String album, {
    required String subject,
    required AlbumRole role,
  }) async {
    if (failure case final error?) throw error;
    list.add((id: subject, subject: subject, role: role, etag: null));
  }

  @override
  Future<RoleChange> setRole(
    String album,
    AlbumShare share,
    AlbumRole role,
  ) async {
    if (answer case final answer?) return answer;
    final at = list.indexWhere((other) => other.id == share.id);
    list[at] = (id: share.id, subject: share.subject, role: role, etag: null);
    return RoleChange.done;
  }

  @override
  Future<void> end(String id) async => list.removeWhere((s) => s.id == id);
}

http.Client _members() => MockClient(
  (_) async => http.Response(
    jsonEncode({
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
    }),
    200,
    headers: {'content-type': 'application/json'},
  ),
);

void main() {
  late Directory locks;
  late _Shares shares;

  setUpAll(loadBundledFont);
  setUp(() async {
    locks = await Directory.systemTemp.createTemp('album-share-german');
    shares = _Shares();
  });
  tearDown(() => locks.delete(recursive: true));

  for (final (language, scale) in [
    (StubeLanguage.german, 1.0),
    (StubeLanguage.germanFormal, 2.0),
  ]) {
    final formal = language == StubeLanguage.germanFormal;
    String say(String informal, String polite) => formal ? polite : informal;

    Future<void> open(
      WidgetTester tester, {
      Future<bool> Function(String album)? filledByBackup,
    }) async {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final session = await albumSession(
        tester,
        accountId: _alex,
        locks: locks,
        household: _household,
      );
      final client = _members();
      addTearDown(client.close);
      await tester.pumpWidget(
        StubeLanguageScope(
          language: language,
          chosen: language,
          child: MaterialApp(
            theme: StubeTheme.light(),
            home: StubeTranslated(
              child: Scaffold(
                body: AlbumShareView(
                  album: PhotosAlbumSummary.fromJson(const {
                    'count': 3,
                    'description': '',
                    'id': _album,
                    'owner': _alex,
                    'role': 'owner',
                    'shared': true,
                    'title': 'Hof',
                    'updated_at': '2026-01-01T00:00:00Z',
                  }),
                  session: session,
                  httpClient: client,
                  isSessionActive: (_) => true,
                  onAuthenticationFailure: (_) async {},
                  onRetryAfter: (_) {},
                  onChanged: () {},
                  onBack: () {},
                  fillsPage: true,
                  sharing: shares,
                  filledByBackup: filledByBackup,
                ),
              ),
            ),
          ),
        ),
      );
      await settle(tester);
    }

    Future<void> tap(WidgetTester tester, Finder target) async {
      await tester.ensureVisible(target);
      await tester.pumpAndSettle();
      await tester.tap(target);
      await tester.pump();
      await settle(tester);
      await tester.pumpAndSettle();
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

    testWidgets('sharing_an_album_is_in_${language.name}', (tester) async {
      await open(tester);
      expect(find.text('„Hof“ teilen'), findsOneWidget);
      expect(find.byTooltip('Zurück zum Album'), findsOneWidget);
      expect(find.text('Mit niemandem im Haushalt geteilt'), findsOneWidget);
      expect(find.text('Alle im Haushalt'), findsOneWidget);
      checkScreen(tester);

      await tap(tester, find.bySemanticsLabel('Teilen: Bea'));
      expect(find.text('Bea kann dieses Album jetzt sehen.'), findsOneWidget);
      checkScreen(tester);

      await tap(tester, find.bySemanticsLabel('Zugriff für Bea: Ansehen'));
      expect(
        find.text('Auch eigene Fotos hinzufügen und wieder entfernen.'),
        findsOneWidget,
      );
      checkScreen(tester);
      await tap(tester, find.text('Ansehen und hinzufügen'));
      expect(
        find.text('Für Bea gilt jetzt „Ansehen und hinzufügen“.'),
        findsOneWidget,
      );

      await tap(tester, find.bySemanticsLabel('Teilen: Alle im Haushalt'));
      expect(
        find.text('Alle im Haushalt können dieses Album jetzt sehen.'),
        findsOneWidget,
      );
      await tap(tester, find.bySemanticsLabel('Entfernen: Bea'));
      expect(find.text('Nicht mehr mit Bea teilen?'), findsOneWidget);
      expect(
        find.text(
          'Das Album bleibt über „Alle im Haushalt“ sichtbar. Fotos hinzufügen geht dann nicht mehr.',
        ),
        findsOneWidget,
      );
      checkScreen(tester);
      await tap(tester, find.text('Nicht mehr teilen'));
      expect(
        find.text(
          'Bea kann dieses Album weiterhin über „Alle im Haushalt“ sehen.',
        ),
        findsOneWidget,
      );
      checkScreen(tester);
    });

    testWidgets('a_change_that_did_not_go_through_is_in_${language.name}', (
      tester,
    ) async {
      shares.failure = const FormatException('no');
      await open(tester);
      await tap(tester, find.bySemanticsLabel('Teilen: Bea'));
      expect(
        find.text(
          'Das Album konnte nicht geteilt werden. ${say('Versuche', 'Versuchen Sie')} es noch einmal.',
        ),
        findsOneWidget,
      );

      shares
        ..failure = null
        ..answer = RoleChange.changed;
      await tap(tester, find.bySemanticsLabel('Teilen: Bea'));
      await tap(tester, find.bySemanticsLabel('Zugriff für Bea: Ansehen'));
      await tap(tester, find.text('Ansehen und hinzufügen'));
      expect(
        find.textContaining('Der Zugriff für Bea wurde inzwischen geändert.'),
        findsOneWidget,
      );
      checkScreen(tester);
    });

    testWidgets('what_the_backup_adds_is_in_${language.name}', (tester) async {
      var fails = true;
      await open(
        tester,
        filledByBackup: (_) async =>
            fails ? throw const FormatException('no') : true,
      );
      expect(find.textContaining('Es ließ sich nicht prüfen'), findsOneWidget);
      checkScreen(tester);
      fails = false;
      await tap(tester, find.text('Sicherung noch einmal prüfen'));
      expect(find.textContaining('Die Sicherung fügt neue'), findsOneWidget);
      checkScreen(tester);
    });

    test('every_other_text_of_sharing_is_in_${language.name}', () {
      final says = GermanAlbumShareWords(formal: formal);
      check([
        says.someoneElse,
        says.intro(adding: false),
        says.updating,
        says.addsThroughEveryone,
        for (final count in [null, 0, 1, 5]) says.notShown(count),
        says.checkingBackup,
        for (final name in [null, 'Bea']) ...[
          says.access(name),
          says.changing(name),
          says.stopQuestion(name),
          says.canSee(name, add: true),
          says.stillSees(name),
          says.noLongerShared(name),
          says.roleSet(name, AlbumRole.view),
          says.removedMeanwhile(name),
          says.changedMeanwhile(name),
          says.notChanged(name),
        ],
        says.keepsThroughEveryone(losesAdding: false),
        says.namedKeep,
        says.accessEnds,
        says.notRead,
        says.notRemoved,
      ]);
    });
  }
}
