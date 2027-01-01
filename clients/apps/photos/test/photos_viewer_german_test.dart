// The photo viewer, the photo's details, the panel that sends or saves a copy and the video page
// in German, with "du" and with "Sie". None of it is left in English, on a small phone too.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/src/photos_link_problem.dart';
import 'package:stube_photos/src/texts/send_copy_words_de.dart';
import 'package:stube_photos/src/texts/viewer_words.dart';
import 'package:stube_photos/src/texts/viewer_words_de.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/bundled_font.dart';
import 'support/german_screen.dart';
import 'support/library_session.dart';
import 'support/send_copy_fixture.dart';

const _id = 'stube:photos:asset:0190aa00-0000-7000-8000-000000000001';

final _pixel = base64.decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAQAAAADCAIAAAA7ljmRAAAAEElEQVR4nGPQyEuBIwacHADh2wu5hTdt7AAAAABJRU5ErkJggg==',
);

const _details = {
  'account_state': {'archived': false, 'favourite': false, 'hidden': false},
  'camera': {'make': 'Example', 'model': 'Pocket 3'},
  'file_name': 'IMG_2041.HEIC',
  'has_motion': true,
  'height': 3024,
  'width': 4032,
  'id': _id,
  'kind': 'photo',
  'media_type': 'image/heic',
  'revision': 1,
  'size': 3214567,
  'source': {'file': 'stube:files:file:0190aa00-0000-7000-8000-000000000001'},
  'sources': {'description': 'file', 'location': 'file', 'taken': 'file-name'},
  'state': 'ready',
  'taken_at': '2026-07-04T10:00:00Z',
  'taken_local': '2026-07-04T12:00:00',
};

PhotosTimelineBucketItem _photo(int n, {String taken = '2026-07-04 12:00'}) =>
    PhotosTimelineBucketItem(
      id: '${_id.substring(0, _id.length - 1)}$n',
      kind: 'photo',
      thumbV: 'v1',
      favourite: false,
      takenLocal: taken,
      thumbhash: null,
      durationMs: null,
      hasMotion: true,
      archived: false,
    );

/// The words on buttons and pictures, which only a tooltip or a screen reader shows.
Iterable<String> _spoken(WidgetTester tester) => [
  for (final tip in tester.widgetList<Tooltip>(find.byType(Tooltip)))
    ?tip.message,
  for (final node in tester.widgetList<Semantics>(find.byType(Semantics))) ...[
    ?node.properties.label,
    ?node.properties.hint,
  ],
];

const _left = {
  'Photo',
  'Photo info',
  'Photo preview',
  'Preview',
  'Cancel',
  'Dismiss',
  'Remove',
  'More actions',
  'Send copy',
  'Zoom in',
  'Reset zoom',
  'Next photo',
  'Previous photo',
  'Close',
  'Play',
  'Loading photo',
};

void main() {
  late Directory work;
  late FakeSaver saver;

  // The test font is far wider than the app's, so nothing would fit on a small phone.
  setUpAll(loadBundledFont);

  Future<(AccountSession, PhotosSendCopyService)> prepare(
    WidgetTester tester, {
    required StubeLanguage language,
    required double scale,
  }) async {
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    tester.platformDispatcher.textScaleFactorTestValue = scale;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.runAsync(() async {
      work = await Directory.systemTemp.createTemp('photos-viewer-german');
      Directory('${work.path}/locks').createSync();
    });
    addTearDown(() => work.deleteSync(recursive: true));
    final session = await librarySession(
      tester,
      Directory('${work.path}/locks'),
    );
    saver = FakeSaver();
    return (
      session,
      PhotosSendCopyService(
        sharer: FakeSharer(),
        saver: saver,
        tempRoot: () async => work,
        sweepsShareCache: false,
      ),
    );
  }

  Widget app(StubeLanguage language, Widget home) => MaterialApp(
    theme: StubeTheme.light(),
    builder: (_, child) =>
        StubeLanguageScope(language: language, child: child!),
    // As in Hub, whose Photos pages are still in English.
    home: StubeUntranslated(child: home),
  );

  PhotosLibraryPreviewClientFactory clients(MockClient client) =>
      ({required session, required isCurrent}) => OwnerAlbumContentsClient(
        session: session,
        httpClient: client,
        isCurrent: isCurrent,
        onAuthenticationFailure: (_) async {},
        endSessionOnAuthenticationFailure: false,
      );

  MockClient server({bool pictures = true, bool details = true}) =>
      MockClient((request) async {
        final path = request.url.path;
        if (path.contains('/thumbnail/') || path.endsWith('/original')) {
          if (!pictures) throw http.ClientException('offline');
          return http.Response.bytes(_pixel, 200);
        }
        if (!details) throw http.ClientException('offline');
        return http.Response(
          jsonEncode({
            ..._details,
            // The server names the place in the language that the app asks for.
            'place': (request.headers['accept-language'] ?? '').startsWith('de')
                ? const {
                    'city': 'München',
                    'region': 'Bayern',
                    'country': 'DE',
                    'country_name': 'Deutschland',
                  }
                : const {
                    'city': 'Munich',
                    'region': 'Bavaria',
                    'country': 'DE',
                    'country_name': 'Germany',
                  },
          }),
          200,
          headers: {'content-type': 'application/json; charset=utf-8'},
        );
      });

  final surface = find.byKey(
    const ValueKey('photos-library-still-zoom-surface'),
  );

  /// The picture is on screen and decoded, so that it can be enlarged.
  Future<void> shown(WidgetTester tester) => settle(
    tester,
    done: () =>
        surface.evaluate().isNotEmpty && !tester.getSize(surface).isEmpty,
  );

  for (final (language, scale) in [
    (StubeLanguage.german, 1.0),
    (StubeLanguage.germanFormal, 2.0),
  ]) {
    final formal = language == StubeLanguage.germanFormal;

    void check(WidgetTester tester) {
      expectGerman(tester, formal: formal);
      expect(textsOnScreen(tester).where(_left.contains), isEmpty);
      expect(
        _spoken(tester).where(
          (text) =>
              // Flutter's own name of an open menu.
              text != 'Pop-up-Menü' &&
              (_left.contains(text) ||
                  (formal ? isInformalOrEnglish(text) : text.contains(' to '))),
        ),
        isEmpty,
      );
    }

    testWidgets('the_viewer_is_in_${language.name}', (tester) async {
      final (session, copies) = await prepare(
        tester,
        language: language,
        scale: scale,
      );
      var item = _photo(1);
      String Function(BuildContext)? notice;
      late StateSetter rebuild;
      final stills = [_photo(1), _photo(2)];
      await tester.pumpWidget(
        app(
          language,
          StatefulBuilder(
            builder: (_, setState) {
              rebuild = setState;
              return PhotosLibraryStillPreview(
                session: session,
                item: item,
                isSessionActive: (_) => true,
                isCurrent: () => true,
                ownershipChanges: ValueNotifier(0),
                createClient: clients(server()),
                onAssetDenied: () {},
                onReauthenticationRequired: () {},
                retryDeadline: () => null,
                onRetryAfter: (_) {},
                openSourceFile: (_, _) async => false,
                sendCopy: copies,
                order: PhotosLibraryStillOrder(stills, item),
                month: DateTime(2026, 7),
                notice: notice,
                attribution: (says) => says.addedBy(null),
                removal: (
                  question: (says) => says.removalQuestion(
                    album: 'Ostsee',
                    video: false,
                    clip: true,
                    others: true,
                    names: true,
                    adder: null,
                  ),
                  run: () async =>
                      (ViewerWords says) => says.removalFailed('Not today'),
                ),
                onSetCover: () {},
                onMove: (_) {
                  setState(() => item = stills[1]);
                  return true;
                },
              );
            },
          ),
        ),
      );
      check(tester);
      await shown(tester);
      check(tester);
      expect(find.text('Foto 1 von 2'), findsOneWidget);
      expect(find.bySemanticsLabel('Foto 1 von 2, Juli 2026'), findsOneWidget);
      expect(find.byTooltip('Zurück zur Mediathek'), findsOneWidget);

      // Enlarged.
      await tester.tap(surface);
      await tester.pump(const Duration(milliseconds: 50));
      await tester.tap(surface);
      await tester.pumpAndSettle();
      expect(find.byTooltip('Zoom zurücksetzen'), findsOneWidget);
      check(tester);
      expect(
        tester.takeAnnouncements().map((said) => said.message),
        containsAll(<Object>['Foto 1 von 2', startsWith('Vergrößert.')]),
      );
      await tester.tap(find.byTooltip('Zoom zurücksetzen'));
      await tester.pumpAndSettle();

      // The details.
      await tester.tap(find.byTooltip('Fotoinfos'));
      await tester.pump();
      check(tester);
      await settle(
        tester,
        done: () => find.byIcon(Icons.image_outlined).evaluate().isNotEmpty,
      );
      await tester.pumpAndSettle();
      check(tester);
      expect(find.text('Samstag, 4. Juli 2026 · 12:00'), findsOneWidget);
      expect(
        find.text('Aus dem Dateinamen; Zeitzone unbekannt'),
        findsOneWidget,
      );
      expect(find.textContaining('3,2 MB'), findsOneWidget);
      expect(find.text('München, Bayern, Deutschland'), findsOneWidget);
      final open = find.text('In Dateien öffnen', skipOffstage: false);
      await tester.ensureVisible(open);
      await tester.pumpAndSettle();
      await tester.tap(open);
      await tester.pumpAndSettle();
      expect(
        find.text(
          'Diese Datei konnte nicht geöffnet werden.',
          skipOffstage: false,
        ),
        findsOneWidget,
      );
      check(tester);
      await tester.tap(find.byTooltip('Fotoinfos schließen'));
      await tester.pumpAndSettle();

      // A copy: sent, then saved.
      await tester.tap(
        find.byKey(const ValueKey('photos-library-still-send-copy')),
      );
      await tester.pump();
      check(tester);
      await tester.ensureVisible(find.text('Vorschau'));
      await tester.tap(find.text('Vorschau'));
      await tester.pump();
      check(tester);
      final cancel = find.byKey(const ValueKey('photos-send-copy-back'));
      await tester.ensureVisible(cancel);
      await tester.tap(cancel);
      await tester.pump();
      final save = find.byKey(
        const ValueKey('photos-library-still-save-to-device'),
      );
      await tester.tap(save);
      await tester.pump();
      check(tester);
      final confirm = find.byKey(const ValueKey('photos-send-copy-confirm'));
      await tester.ensureVisible(confirm);
      saver.failure = PhotosCopySaveFailure.permissionDenied;
      await tester.tap(confirm);
      await tester.pump();
      check(tester);
      final dismiss = find.byKey(const ValueKey('photos-send-copy-dismiss'));
      await settle(tester, done: () => dismiss.evaluate().isNotEmpty);
      check(tester);
      expect(find.textContaining('in den Einstellungen'), findsOneWidget);
      await tester.ensureVisible(dismiss);
      await tester.tap(dismiss);
      await tester.pump();

      // Out of the album.
      await tester.tap(find.byTooltip('Weitere Aktionen'));
      await tester.pumpAndSettle();
      check(tester);
      await tester.tap(find.text('Aus Album entfernen'));
      await tester.pumpAndSettle();
      check(tester);
      expect(find.textContaining('samt Clip'), findsOneWidget);
      await tester.tap(find.text('Entfernen'));
      await tester.pumpAndSettle();
      expect(find.text('Entfernen ging nicht.'), findsOneWidget);
      check(tester);
      await tester.tap(find.text('Abbrechen'));
      await tester.pumpAndSettle();

      // Another photo, and what its owner says meanwhile.
      await tester.tap(find.byTooltip('Nächstes Foto'));
      await tester.pump();
      await shown(tester);
      expect(
        tester.takeAnnouncements().map((said) => said.message),
        contains('Foto 2 von 2. Letztes Foto in diesem Monat'),
      );
      check(tester);
      rebuild(
        () => notice = (context) => ViewerWords.of(context).loadingMonth(
          MaterialLocalizations.of(context).formatMonthYear(DateTime(2026, 6)),
        ),
      );
      await tester.pump();
      expect(find.text('Juni 2026 wird geladen …'), findsOneWidget);
      check(tester);
    });

    testWidgets('the_video_page_is_in_${language.name}', (tester) async {
      final (session, copies) = await prepare(
        tester,
        language: language,
        scale: scale,
      );
      // The message of a failed video needs this height with large text, in English too.
      tester.view.physicalSize = const Size(320, 2400);
      for (final motion in [false, true]) {
        await tester.pumpWidget(
          app(
            language,
            PhotosVideoPage(
              key: UniqueKey(),
              assetId: _id,
              motion: motion,
              session: session,
              isCurrent: () => true,
              createClient: clients(server(pictures: false, details: false)),
              onReauthenticationRequired: () {},
              copies: copies,
              attribution: (says) => says.addedBy('Alex'),
              onSetCover: () {},
              removal: (
                question: (says) => says.removalQuestion(
                  album: 'Ostsee',
                  video: true,
                  clip: false,
                  others: false,
                  names: false,
                  adder: null,
                ),
                run: () async => null,
              ),
            ),
          ),
        );
        check(tester);
        final failed = find.text('Dieses Video lässt sich nicht abspielen');
        await settle(tester, done: () => failed.evaluate().isNotEmpty);
        check(tester);
      }
      await tester.tap(find.byTooltip('Weitere Aktionen'));
      await tester.pumpAndSettle();
      check(tester);
      await tester.tap(find.text('Aus Album entfernen'));
      await tester.pumpAndSettle();
      check(tester);
    });

    testWidgets('what_did_not_load_is_in_${language.name}', (tester) async {
      final (session, _) = await prepare(
        tester,
        language: language,
        scale: scale,
      );
      await tester.pumpWidget(
        app(
          language,
          PhotosLibraryStillPreview(
            session: session,
            item: _photo(1, taken: ''),
            isSessionActive: (_) => true,
            isCurrent: () => true,
            ownershipChanges: ValueNotifier(0),
            createClient: clients(server(pictures: false)),
            onAssetDenied: () {},
            onReauthenticationRequired: () {},
            retryDeadline: () => null,
            onRetryAfter: (_) {},
          ),
        ),
      );
      final failed = find.text('Die Vorschau wurde nicht geladen');
      await settle(tester, done: () => failed.evaluate().isNotEmpty);
      expect(find.text('Foto'), findsOneWidget);
      check(tester);

      for (final thing in ['album', 'photo', 'video', 'clip']) {
        for (final problem in const [
          StubeProblem(type: 'x', title: 'Not found', status: 404),
          ViewerProblem.info,
          ViewerProblem.display,
          ViewerProblem.open,
          ViewerProblem.play,
        ]) {
          await tester.pumpWidget(
            app(
              language,
              StubeTranslated(
                child: Scaffold(
                  body: SingleChildScrollView(
                    child: PhotosLinkProblem(
                      thing: thing,
                      problem: problem,
                      onRetry: () {},
                    ),
                  ),
                ),
              ),
            ),
          );
          check(tester);
        }
      }
    });

    test('every answer about a copy is in ${language.name}', () {
      final says = GermanSendCopyWords(formal: formal);
      final viewer = GermanViewerWords(formal: formal);
      final texts = [
        for (final video in [false, true]) ...[
          says.sendOriginal(video: video),
          for (final motion in SavedMotion.values) ...[
            says.saved(motion),
            for (final again in [false, true])
              says.save('iPhone', video: video, again: again, motion: motion),
          ],
          for (final action in PhotosCopyAction.values)
            for (final preview in [false, true])
              for (final status in PhotosSendCopyStatus.values)
                ?says.failure(
                  status,
                  'phone',
                  preview: preview,
                  action: action,
                  video: video,
                ),
        ],
        for (final fault in MonthFault.values)
          viewer.monthFailed('Juni 2026', fault, 'Slow down'),
        viewer.removeLater,
        viewer.loadingMore,
        viewer.moreFailed,
        viewer.detailFailed,
        viewer.detailUnavailable,
      ];
      if (formal) {
        expect(texts.where(isInformalOrEnglish), isEmpty);
      } else {
        expect(texts.where((text) => text.contains(' the ')), isEmpty);
        expect(texts.where((text) => text.contains('Ihre')), isEmpty);
      }
    });
  }

  testWidgets('beside the grid the viewer speaks as the grid does', (
    tester,
  ) async {
    final (session, _) = await prepare(
      tester,
      language: StubeLanguage.german,
      scale: 1,
    );
    var beside = true;
    late StateSetter rebuild;
    await tester.pumpWidget(
      app(
        StubeLanguage.german,
        StatefulBuilder(
          builder: (_, setState) {
            rebuild = setState;
            return PhotosLibraryStillPreview(
              session: session,
              item: _photo(1),
              isSessionActive: (_) => true,
              isCurrent: () => true,
              ownershipChanges: ValueNotifier(0),
              createClient: clients(server()),
              onAssetDenied: () {},
              onReauthenticationRequired: () {},
              retryDeadline: () => null,
              onRetryAfter: (_) {},
              order: PhotosLibraryStillOrder([_photo(1), _photo(2)], _photo(1)),
              month: DateTime(2026, 7),
              beside: beside,
            );
          },
        ),
      ),
    );
    await shown(tester);
    expect(find.byTooltip('Close photo'), findsOneWidget);
    expect(find.text('Photo 1 of 2'), findsOneWidget);
    expect(find.bySemanticsLabel('Photo 1 of 2, July 2026'), findsOneWidget);

    // The window became too narrow for both: the viewer takes the whole page.
    rebuild(() => beside = false);
    await tester.pump();
    expect(tester.takeException(), isNull);
    expect(surface, findsOneWidget);
    expect(find.text('Foto 1 von 2'), findsOneWidget);
  });

  testWidgets('the albums to choose from are in German', (tester) async {
    final (session, _) = await prepare(
      tester,
      language: StubeLanguage.german,
      scale: 1,
    );
    await tester.pumpWidget(
      app(
        StubeLanguage.german,
        PhotosLibraryStillPreview(
          session: session,
          item: _photo(1),
          isSessionActive: (_) => true,
          isCurrent: () => true,
          ownershipChanges: ValueNotifier(0),
          createClient: clients(server()),
          onAssetDenied: () {},
          onReauthenticationRequired: () {},
          retryDeadline: () => null,
          onRetryAfter: (_) {},
        ),
      ),
    );
    await shown(tester);
    await tester.tap(find.byTooltip('Zu Album hinzufügen'));
    await tester.pump();
    expect(find.text('Zu Album hinzufügen'), findsOneWidget);
    expect(find.byTooltip('Zurück'), findsOneWidget);
  });
}
