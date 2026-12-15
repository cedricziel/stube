import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/app_root.dart';
import 'package:photos/photos_library_still_preview.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'app_fixture.dart';

/// The production Library screens that are exported and asserted together.
enum LibraryCapture {
  library('library', Size(390, 844)),
  compact('library-320-short', Size(320, 480)),
  empty('library-empty', Size(390, 844)),
  error('library-error', Size(390, 844)),
  stillViewer('still-viewer', Size(390, 844)),
  stillViewerZoomed('still-viewer-zoomed', Size(390, 844)),
  stillViewerCompact('still-viewer-320-short', Size(320, 480));

  const LibraryCapture(this.screen, this.size);

  final String screen;
  final Size size;

  /// Whether the capture opens the third still of the month in the viewer.
  bool get opensViewer =>
      this == stillViewer ||
      this == stillViewerZoomed ||
      this == stillViewerCompact;

  static LibraryCapture? named(String screen) {
    for (final capture in values) {
      if (capture.screen == screen) return capture;
    }
    return null;
  }
}

String _id(int index) =>
    '00000000-0000-7000-8000-${index.toRadixString(16).padLeft(12, '0')}';

final _july = [for (var i = 1; i <= 7; i++) _id(i)];
final _june = [for (var i = 11; i <= 13; i++) _id(i)];

/// Every asset uuid this fixture can serve.
final syntheticLibraryAssets = {..._july, ..._june};

const _palette = [
  0xffb5122f,
  0xff99c62c,
  0xffb32bd0,
  0xff1f77b4,
  0xffe08a1e,
  0xff2a9d8f,
];

http.Response _json(Object body) => http.Response(
  jsonEncode(body),
  200,
  headers: {'content-type': 'application/json'},
);

/// A synthetic Photos server for one [LibraryCapture]: two months of
/// generated colour thumbnails, an empty index, or a first request that fails.
class LibraryCaptureFixture {
  LibraryCaptureFixture(this.capture);

  final LibraryCapture capture;
  final paths = <String>[];
  var _indexReads = 0;

  late final http.Client client = MockClient(_respond);

  Future<http.Response> _respond(http.Request request) async {
    final path = request.url.path;
    paths.add(path);
    if (path == '/oauth/token') {
      return _json({
        'access_token': accessToken,
        'refresh_token': refreshToken,
        'expires_in': 3600,
      });
    }
    if (path == '/api/photos/v1/timeline/buckets') {
      _indexReads++;
      if (capture == LibraryCapture.error && _indexReads == 1) {
        return http.Response(
          jsonEncode({
            'type': 'urn:stube:problem:unavailable',
            'title': 'Synthetic outage',
            'status': 503,
          }),
          503,
          headers: {'content-type': 'application/problem+json'},
        );
      }
      return _json({
        'buckets': capture == LibraryCapture.empty
            ? <Object>[]
            : [
                {'count': _july.length, 'etag': 'july', 'key': '2026-07'},
                {'count': _june.length, 'etag': 'june', 'key': '2026-06'},
              ],
      });
    }
    if (path.startsWith('/api/photos/v1/timeline/buckets/')) {
      final key = request.url.pathSegments.last;
      final ids = key == '2026-07' ? _july : _june;
      return _json({
        'items': [
          for (var i = 0; i < ids.length; i++)
            {
              'archived': false,
              'favourite': false,
              'has_motion': false,
              'id': 'stube:photos:asset:${ids[i]}',
              'kind': 'photo',
              'taken_local': '$key-${i < 4 ? '05' : '04'}T12:00:00',
              'thumb_v': 'synthetic-v1',
            },
        ],
      });
    }
    if (path.contains('/thumbnail/')) {
      return http.Response.bytes(_thumbnail(path), 200);
    }
    return http.Response('', 404);
  }

  /// Renders the generated thumbnails; call before [app].
  Future<void> prepare(WidgetTester tester) => tester.runAsync(() async {
    if (capture == LibraryCapture.empty) return;
    for (var colour = 0; colour < _palette.length; colour++) {
      _pictures[colour] ??= await _render(_palette[colour], 64);
      _previews[colour] ??= await _render(_palette[colour], 512);
    }
  });

  /// The production app, restored signed in to the synthetic account in [phone].
  Widget app(Phone phone) => MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: StubeTheme.light().copyWith(splashFactory: NoSplash.splashFactory),
    home: AppRoot(
      httpClient: client,
      openStorage: phone.open,
      secrets: phone.secrets,
      browser: _NoBrowser(),
      lockTimeout: const Duration(milliseconds: 200),
    ),
  );

  /// Waits until the screen shows what [capture] is about, and fails if it does not.
  Future<void> settleScreen(WidgetTester tester) async {
    await settle(
      tester,
      done: () => switch (capture) {
        LibraryCapture.library ||
        LibraryCapture.compact ||
        LibraryCapture.stillViewer ||
        LibraryCapture.stillViewerZoomed ||
        LibraryCapture.stillViewerCompact => _decodedPictures() >= 3,
        LibraryCapture.empty =>
          find.text('No photos yet').evaluate().isNotEmpty,
        LibraryCapture.error => find.text('Retry').evaluate().isNotEmpty,
      },
    );
    switch (capture) {
      case LibraryCapture.library ||
          LibraryCapture.compact ||
          LibraryCapture.stillViewer ||
          LibraryCapture.stillViewerZoomed ||
          LibraryCapture.stillViewerCompact:
        expect(_decodedPictures(), greaterThanOrEqualTo(3));
        expect(find.text('Retry'), findsNothing);
      case LibraryCapture.empty:
        expect(find.text('No photos yet'), findsOneWidget);
      case LibraryCapture.error:
        expect(find.text('Retry'), findsOneWidget);
    }
    if (capture.opensViewer) await _openViewer(tester);
  }

  /// Opens the third still of the newest month, waits for its preview to
  /// decode and, for the zoomed capture, double-taps it to 2x.
  Future<void> _openViewer(WidgetTester tester) async {
    await tester.tap(find.byType(StubeMediaTile).at(2));
    await settle(tester, done: _viewerPictureShown);
    expect(find.text('Still preview'), findsOneWidget);
    expect(find.text('Photo 3 of 7'), findsOneWidget);
    expect(_viewerPictureShown(), isTrue);
    final reset = find.byKey(const ValueKey('photos-library-still-reset'));
    if (capture == LibraryCapture.stillViewerZoomed) {
      await tester.tap(
        find.byKey(const ValueKey('photos-library-still-image')),
      );
      await tester.pump(const Duration(milliseconds: 60));
      await tester.tap(
        find.byKey(const ValueKey('photos-library-still-image')),
      );
      await settle(tester, done: () => reset.evaluate().isNotEmpty);
      expect(reset, findsOneWidget);
    } else {
      expect(reset, findsNothing);
    }
  }
}

bool _viewerPictureShown() => find
    .descendant(
      of: find.byType(PhotosLibraryStillPreview),
      matching: find.byType(RawImage),
    )
    .evaluate()
    .any((element) => (element.widget as RawImage).image != null);

class _NoBrowser implements BrowserAuthenticator {
  @override
  Future<Uri?> authenticate(Uri authorizationUrl) async => null;
}

int _decodedPictures() => find
    .byType(RawImage)
    .evaluate()
    .where((element) => (element.widget as RawImage).image != null)
    .length;

final _pictures = <int, Uint8List>{};
final _previews = <int, Uint8List>{};

Uint8List _thumbnail(String path) {
  final id = RegExp(r'assets/([^/]+)/thumbnail').firstMatch(path)!.group(1)!;
  final index = int.parse(id.substring(id.length - 12), radix: 16);
  final pictures = path.endsWith('/thumbnail/preview') ? _previews : _pictures;
  return pictures[index % _palette.length]!;
}

Future<Uint8List> _render(int colour, int side) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder)
    ..scale(side / 64)
    ..drawColor(ui.Color(colour), ui.BlendMode.src);
  final paint = ui.Paint()..color = const ui.Color(0xfff5e6ca);
  canvas
    ..drawCircle(const ui.Offset(22, 24), 12, paint)
    ..drawRect(const ui.Rect.fromLTWH(34, 30, 22, 25), paint);
  final picture = recorder.endRecording();
  final image = await picture.toImage(side, side);
  final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
  image.dispose();
  picture.dispose();
  return bytes!.buffer.asUint8List();
}
