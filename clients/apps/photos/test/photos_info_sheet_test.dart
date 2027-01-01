import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/src/photos_linked_photo.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/library_session.dart';

const _id = '0190aa00-0000-7000-8000-000000000001';

final _pixel = base64.decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAQAAAADCAIAAAA7ljmRAAAAEElEQVR4nGPQyEuBIwacHADh2wu5hTdt7AAAAABJRU5ErkJggg==',
);

/// What the server answers for a photo. A person it was only shared with gets no place and no
/// source file.
Map<String, Object?> _asset({bool full = true, String taken = 'exif'}) => {
  'account_state': {'archived': false, 'favourite': false, 'hidden': false},
  'camera': full
      ? {'make': 'Example', 'model': 'Pocket 3'}
      : <String, Object?>{},
  'file_name': full ? 'IMG_2041.HEIC' : '2026-07-04_120000.heic',
  'has_motion': false,
  if (full) 'height': 3024,
  if (full) 'width': 4032,
  'id': 'stube:photos:asset:$_id',
  'kind': 'photo',
  'media_type': 'image/heic',
  if (full)
    'place': {'city': 'Hamburg', 'country': 'DE', 'country_name': 'Germany'},
  'revision': 1,
  'size': 3214567,
  if (full) 'source': {'file': 'stube:files:file:$_id'},
  'sources': {'description': 'file', 'location': 'file', 'taken': taken},
  'state': 'ready',
  'taken_at': '2026-07-04T10:00:00Z',
  'taken_local': '2026-07-04T12:00:00',
};

const _phone = Size(390, 844);
const _date = 'Saturday, July 4, 2026 · 12:00 PM';
const _file = '4032 × 3024 · 3.2 MB';

void main() {
  late Directory locks;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-info');
  });
  tearDown(() => locks.delete(recursive: true));

  final sheet = find.byKey(const ValueKey('photos-info-sheet'));
  final button = find.byTooltip('Photo info');
  final preview = find.byKey(
    const ValueKey('photos-library-still-zoom-surface'),
  );

  Future<void> open(
    WidgetTester tester, {
    Size size = _phone,
    bool full = true,
    String taken = 'exif',
    bool files = false,
    double textScale = 1,
    bool use24h = false,
  }) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final session = await librarySession(tester, locks);
    final client = MockClient(
      (request) async => request.url.path.endsWith('/assets/$_id')
          ? http.Response(
              jsonEncode(_asset(full: full, taken: taken)),
              200,
              headers: {'content-type': 'application/json; charset=utf-8'},
            )
          : http.Response.bytes(_pixel, 200),
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context).copyWith(
            textScaler: TextScaler.linear(textScale),
            alwaysUse24HourFormat: use24h,
          ),
          child: child!,
        ),
        home: PhotosLinkedPhoto(
          assetId: 'stube:photos:asset:$_id',
          session: session,
          isSessionActive: (_) => true,
          onReauthenticationRequired: () {},
          openSourceFile: files ? (_, _) async => true : null,
          createClient: ({required session, required isCurrent}) =>
              OwnerAlbumContentsClient(
                session: session,
                httpClient: client,
                isCurrent: isCurrent,
                onAuthenticationFailure: (_) async {},
                endSessionOnAuthenticationFailure: false,
              ),
        ),
      ),
    );
    await settle(tester, done: () => preview.evaluate().isNotEmpty);
  }

  Future<void> openInfo(WidgetTester tester) async {
    await tester.tap(button);
    await settle(
      tester,
      done: () => find.byIcon(Icons.image_outlined).evaluate().isNotEmpty,
    );
    await tester.pumpAndSettle();
  }

  testWidgets('on a phone it is a sheet over the photo, in this order', (
    tester,
  ) async {
    await open(tester, files: true);
    await openInfo(tester);

    expect(sheet, findsOneWidget);
    expect(preview, findsOneWidget);
    expect(tester.getTopLeft(sheet).dy, greaterThan(_phone.height / 3));
    final tops = [
      _date,
      'Hamburg, Germany',
      'Example Pocket 3',
      'IMG_2041.HEIC',
      _file,
      'Open in Files',
    ].map((words) => tester.getTopLeft(find.text(words)).dy).toList();
    expect(tops, [...tops]..sort());
  });

  testWidgets('a date from the file name says so', (tester) async {
    await open(tester, taken: 'file-name');
    await openInfo(tester);

    final date = tester.getBottomLeft(find.text(_date)).dy;
    final said = find.text('Taken from the file name; time zone unknown');
    expect(tester.getTopLeft(said).dy, greaterThanOrEqualTo(date));
  });

  testWidgets('without a capture date it shows the file’s own time, on the '
      'phone’s clock, and says so', (tester) async {
    await open(tester, taken: 'file-time', use24h: true);
    await openInfo(tester);

    final at = DateTime.utc(2026, 7, 4, 10).toLocal();
    final clock = '${at.hour}'.padLeft(2, '0');
    expect(find.textContaining(' · $clock:00'), findsOneWidget);
    expect(
      find.text(
        'No capture date; this is when the file was added or last changed',
      ),
      findsOneWidget,
    );
  });

  testWidgets('a recorded date says nothing more', (tester) async {
    await open(tester);
    await openInfo(tester);

    expect(find.textContaining('file name;'), findsNothing);
    expect(find.textContaining('No capture date'), findsNothing);
  });

  testWidgets('the button closes it and focus goes back to the info button', (
    tester,
  ) async {
    await open(tester);
    await openInfo(tester);

    await tester.tap(find.byTooltip('Close photo info'));
    await tester.pumpAndSettle();

    expect(sheet, findsNothing);
    expect(
      tester
          .widget<IconButton>(
            find.widgetWithIcon(IconButton, Icons.info_outline),
          )
          .focusNode!
          .hasFocus,
      isTrue,
    );
  });

  for (final (name, close) in <(String, Future<void> Function(WidgetTester))>[
    (
      'a swipe down',
      (tester) =>
          tester.fling(find.text('Photo info'), const Offset(0, 600), 2000),
    ),
    ('a tap on the photo', (tester) => tester.tapAt(const Offset(195, 200))),
    ('the system back', (tester) => tester.binding.handlePopRoute()),
    ('Escape', (tester) => tester.sendKeyEvent(LogicalKeyboardKey.escape)),
  ]) {
    testWidgets('$name closes it and leaves the photo', (tester) async {
      await open(tester);
      await openInfo(tester);

      await close(tester);
      await tester.pumpAndSettle();

      expect(sheet, findsNothing);
      expect(preview, findsOneWidget);
    });
  }

  testWidgets('at a large text size it scrolls to the last row', (
    tester,
  ) async {
    await open(tester, files: true, textScale: 3);
    await openInfo(tester);

    for (var drag = 0; drag < 6; drag++) {
      await tester.drag(sheet, const Offset(0, -300));
      await tester.pumpAndSettle();
    }

    expect(find.text('Open in Files').hitTestable(), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a photo only shared with the person shows what was sent, and '
      'nothing for the rest', (tester) async {
    await open(tester, full: false, files: true);
    await openInfo(tester);

    expect(find.text(_date), findsOneWidget);
    expect(find.text('2026-07-04_120000.heic'), findsOneWidget);
    expect(find.text('3.2 MB'), findsOneWidget);
    expect(find.textContaining('Germany'), findsNothing);
    expect(find.byIcon(Icons.photo_camera_outlined), findsNothing);
    expect(find.text('Open in Files'), findsNothing);
    expect(find.textContaining('Unknown'), findsNothing);
  });

  testWidgets('without a Files to open there is no Open in Files', (
    tester,
  ) async {
    await open(tester);
    await openInfo(tester);

    expect(find.text('Open in Files'), findsNothing);
  });

  testWidgets('the time follows the phone’s 24 hour setting', (tester) async {
    await open(tester, use24h: true);
    await openInfo(tester);

    expect(find.text('Saturday, July 4, 2026 · 12:00'), findsOneWidget);
  });

  testWidgets('a wide window keeps the full page', (tester) async {
    await open(tester, size: const Size(1194, 834));
    await openInfo(tester);

    expect(sheet, findsNothing);
    expect(preview, findsNothing);
    expect(find.text(_date), findsOneWidget);
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
    expect(preview, findsOneWidget);
  });
}
