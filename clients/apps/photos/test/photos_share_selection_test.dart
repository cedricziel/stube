import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/bundled_font.dart';
import 'support/jpeg_fixtures.dart';
import 'support/send_copy_fixture.dart';
import 'support/server_preview.dart';

const _album = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c401';
const _account = 'stube:identity:account:alex';
const _robin = 'stube:identity:account:robin';
const _asset = 'stube:photos:asset:00000000-0000-7000-8000-00000000000';

final _png = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];

void main() {
  late Directory work;
  late FakeSharer sharer;

  setUpAll(() async {
    TestWidgetsFlutterBinding.ensureInitialized();
    await loadBundledFont();
  });
  setUp(() {
    work = Directory.systemTemp.createTempSync('photos-share-selection');
    Directory('${work.path}/tmp').createSync();
    Directory('${work.path}/locks').createSync();
    sharer = FakeSharer();
  });
  tearDown(() => work.deleteSync(recursive: true));

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 60; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 5)),
      );
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  /// Opens an album with a photo per entry of [originals]; null answers 404.
  Future<void> open(
    WidgetTester tester,
    List<List<int>?> originals, {
    String role = 'owner',
    List<String?>? addedBy,
    Size size = const Size(390, 844),
    double textScale = 1,
    int maxTotalBytes = 1 << 20,
  }) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = size;
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    http.Response json(Object body) => http.Response(
      jsonEncode(body),
      200,
      headers: {'content-type': 'application/json'},
    );
    final client = MockClient((request) async {
      final path = request.url.path;
      if (path.endsWith('/thumbnail/preview')) {
        return http.Response.bytes(serverPreview(), 200);
      }
      if (path.contains('/thumbnail/')) {
        return http.Response.bytes(jpegBaseline420, 200);
      }
      if (path.endsWith('/original')) {
        final n = int.parse(path.split('/')[5].split('-').last);
        final bytes = originals[n - 1];
        if (bytes != null) return http.Response.bytes(bytes, 200);
        return http.Response(
          '{"type":"urn:stube:problem:not-found","title":"Gone","status":404}',
          404,
          headers: {'content-type': 'application/problem+json'},
        );
      }
      if (path.endsWith('/assets')) {
        return json({
          'items': [
            for (var i = 0; i < originals.length; i++)
              {
                'archived': false,
                'favourite': false,
                'has_motion': false,
                'id': '$_asset${i + 1}',
                'kind': 'photo',
                'taken_local': '2026-07-1${i}T10:00:00',
                'thumb_v': 'v1',
                'added_by': ?addedBy?[i],
              },
          ],
          'next_cursor': null,
        });
      }
      return http.Response('', 404);
    });
    addTearDown(client.close);
    final session = await albumSession(
      tester,
      accountId: _account,
      locks: Directory('${work.path}/locks'),
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: OwnerAlbumContentsView(
            fillsPage: true,
            album: PhotosAlbumSummary(
              count: originals.length,
              description: '',
              id: _album,
              role: role,
              shared: role != 'owner',
              title: 'Summer',
              updatedAt: DateTime.utc(2026, 7, 20),
            ),
            copies: PhotosSendCopyService(
              sharer: sharer,
              tempRoot: () async => Directory('${work.path}/tmp'),
              sweepsShareCache: false,
              maxTotalBytes: maxTotalBytes,
            ),
            session: session,
            httpClient: client,
            isSessionActive: (_) => true,
            onAuthenticationFailure: (_) async {},
            retryDeadline: (_) => null,
            onRetryAfter: (_, _) {},
            onBack: () {},
          ),
        ),
      ),
    );
    await settle(tester);
  }

  /// Waits for file work, which takes as many turns as it has steps.
  Future<void> waitFor(WidgetTester tester, Finder finder) async {
    for (var i = 0; i < 100 && finder.evaluate().isEmpty; i++) {
      await settle(tester);
    }
  }

  Finder tile(int number) => find.byWidgetPredicate(
    (w) => w is StubeMediaTile && w.item.id == '$_asset$number',
  );

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.ensureVisible(finder);
    await tester.pump();
    await tester.tap(finder);
    await settle(tester);
  }

  Future<void> select(WidgetTester tester, List<int> numbers) async {
    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Select photos'));
    for (final number in numbers) {
      await tap(tester, tile(number));
    }
  }

  bool enabled(WidgetTester tester, String label) =>
      tester
          .widget<TextButton>(find.widgetWithText(TextButton, label))
          .onPressed !=
      null;

  Future<void> share(WidgetTester tester) async {
    await tap(tester, find.text('Share'));
    await tap(tester, find.text('Choose where to send'));
  }

  testWidgets('several_chosen_photos_are_shared', (tester) async {
    await open(tester, [jpegBaseline420, _png]);
    await select(tester, [1, 2]);

    await share(tester);

    expect(sharer.sheets.single.map((f) => f.file.name), [
      'Photo 1.jpg',
      'Photo 2.png',
    ]);
    // Sent, so the choice ends.
    expect(find.textContaining('selected'), findsNothing);
  });

  testWidgets('a dismissed sheet keeps the choice', (tester) async {
    sharer.outcome = PhotosCopyShareOutcome.dismissed;
    await open(tester, [jpegBaseline420, _png]);
    await select(tester, [1, 2]);

    await share(tester);
    await waitFor(tester, find.text('2 selected'));

    expect(sharer.sheets, hasLength(1));
    expect(find.text('2 selected'), findsOneWidget);
  });

  testWidgets('the ones that failed stay chosen', (tester) async {
    await open(tester, [jpegBaseline420, null, _png]);
    await select(tester, [1, 2, 3]);

    await share(tester);
    expect(find.text('2 of 3 are ready. Share those?'), findsOneWidget);
    await tap(tester, find.text('Share 2'));
    expect(
      find.text(
        'Shared 2 of 3. The other 1 could not be fetched and stay selected.',
      ),
      findsOneWidget,
    );
    await tap(tester, find.text('Back'));

    expect(find.text('1 selected'), findsOneWidget);
    expect(tester.widget<StubeMediaTile>(tile(2)).selected, isTrue);
  });

  testWidgets('previews are one tap away when cleaning is refused', (
    tester,
  ) async {
    await open(tester, [jpegBaseline420, _png]);
    await select(tester, [1, 2]);
    await tap(tester, find.text('Share'));
    expect(find.textContaining('can include location data'), findsOneWidget);
    await tap(tester, find.text('Remove metadata (JPEG only)'));
    expect(find.textContaining('JPEG photos only'), findsOneWidget);
    expect(
      find.text(
        'Copies without location or camera data go to the app you choose.',
      ),
      findsOneWidget,
    );
    expect(find.textContaining('unchanged'), findsNothing);

    await tap(tester, find.text('Choose where to send'));
    await waitFor(tester, find.text('Share previews instead'));
    expect(
      find.text('1 of 2 could not be cleaned of metadata. Nothing was shared.'),
      findsOneWidget,
    );
    expect(sharer.sheets, isEmpty);
    await tap(tester, find.text('Share previews instead'));
    for (var i = 0; i < 100 && sharer.sheets.isEmpty; i++) {
      await settle(tester);
    }

    expect(sharer.sheets.single.map((f) => f.bytes), [
      serverPreview(),
      serverPreview(),
    ]);
  });

  for (final (choice, message) in [
    (
      'Original',
      'Too large to share at once. Choose fewer items or share previews.',
    ),
    ('Preview', 'Too large to share at once. Choose fewer videos.'),
  ]) {
    testWidgets('too large with $choice says what helps', (tester) async {
      await open(tester, [jpegBaseline420, _png], maxTotalBytes: 100);
      await select(tester, [1, 2]);
      await tap(tester, find.text('Share'));
      await tap(tester, find.text(choice));

      await tap(tester, find.text('Choose where to send'));
      await waitFor(tester, find.textContaining('Too large'));

      expect(find.text(message), findsOneWidget);
      expect(sharer.sheets, isEmpty);
    });
  }

  testWidgets('another’s photo cannot be shared', (tester) async {
    await open(
      tester,
      [jpegBaseline420, _png],
      role: 'contributor',
      addedBy: const [_account, _robin],
    );
    await select(tester, [1, 2]);

    expect(enabled(tester, 'Share'), isFalse);
    expect(
      find.text(
        'Only photos you added can be shared, removed or added to another '
        'album.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('the choices are a sheet over the photos', (tester) async {
    await open(tester, [jpegBaseline420, _png]);
    await select(tester, [1, 2]);

    await tap(tester, find.text('Share'));

    expect(find.byType(StubeSheet), findsOneWidget);
    // The photos stay behind it.
    expect(tile(1), findsOneWidget);
    expect(find.text('2 selected'), findsOneWidget);

    await tester.binding.handlePopRoute();
    await settle(tester);

    expect(find.byType(StubeSheet), findsNothing);
    expect(find.text('2 selected'), findsOneWidget);
    expect(sharer.sheets, isEmpty);
  });

  testWidgets('a tap beside the sheet cancels like Cancel', (tester) async {
    await open(tester, [jpegBaseline420, _png]);
    await select(tester, [1, 2]);
    await tap(tester, find.text('Share'));

    await tester.tapAt(const Offset(20, 20));
    await settle(tester);

    expect(find.byType(StubeSheet), findsNothing);
    expect(find.text('2 selected'), findsOneWidget);

    // And it opens again.
    await tap(tester, find.text('Share'));
    expect(find.byType(StubeSheet), findsOneWidget);
  });

  testWidgets('a sheet on its way out takes no more taps', (tester) async {
    await open(tester, [jpegBaseline420, _png]);
    await select(tester, [1, 2]);
    await tap(tester, find.text('Share'));

    await tester.tap(find.text('Cancel'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 50));

    expect(find.byType(StubeSheet), findsOneWidget);
    await tester.tap(find.text('Choose where to send'), warnIfMissed: false);
    await tester.tap(find.text('Cancel'), warnIfMissed: false);
    await settle(tester);

    expect(find.byType(StubeSheet), findsNothing);
    expect(find.text('2 selected'), findsOneWidget);
    expect(sharer.sheets, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the question fits large text on a narrow phone', (tester) async {
    await open(
      tester,
      [jpegBaseline420, _png],
      size: const Size(320, 640),
      textScale: 2,
    );
    await select(tester, [1, 2]);
    await tap(tester, find.text('Share'));

    expect(tester.takeException(), isNull);
    // The buttons stay in reach while the choices scroll above them.
    for (final label in ['Cancel', 'Choose where to send']) {
      expect(tester.getBottomLeft(find.text(label)).dy, lessThan(640));
    }
  });
}
