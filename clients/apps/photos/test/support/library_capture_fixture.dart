import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/app_root.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_session.dart';
import 'app_fixture.dart';

/// The production Library screens that are exported and asserted together.
enum LibraryCapture {
  library('library', Size(390, 844)),
  compact('library-320-short', Size(320, 480)),
  empty('library-empty', Size(390, 844)),
  error('library-error', Size(390, 844)),
  stillViewer('still-viewer', Size(390, 844)),
  stillViewerCompact('still-viewer-320-short', Size(320, 480)),
  stillViewerWide('still-viewer-wide', Size(1194, 834)),
  info('still-viewer-info', Size(390, 844));

  const LibraryCapture(this.screen, this.size);

  final String screen;
  final Size size;

  /// Whether the capture opens the third still of the month in the viewer.
  bool get opensViewer =>
      this == stillViewer ||
      this == stillViewerCompact ||
      this == info ||
      this == stillViewerWide;

  static LibraryCapture? named(String screen) {
    for (final capture in values) {
      if (capture.screen == screen) return capture;
    }
    return null;
  }
}

String _id(int index) =>
    '00000000-0000-7000-8000-${index.toRadixString(16).padLeft(12, '0')}';

final _july = [for (var i = 1; i <= 8; i++) _id(i)];

/// The one July video, the last tile; the other seven items are photos.
final _julyVideo = _id(8);

/// Two July photos marked as favourites.
final _julyFavourites = {_id(2), _id(5)};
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

/// The colours of the generated pictures, for another capture fixture's synthetic photos.
const syntheticPalette = _palette;

/// A generated synthetic picture of [side] pixels: [colour] with two light shapes.
Future<Uint8List> renderSyntheticPicture(int colour, int side) =>
    _render(colour, side);

http.Response _json(Object body) => http.Response(
  jsonEncode(body),
  200,
  headers: {'content-type': 'application/json'},
);

/// The metadata of one public discovery request, for the checks that it carries nothing else.
class LibraryDiscoveryRequest {
  const LibraryDiscoveryRequest({
    required this.method,
    required this.host,
    required this.query,
    required this.headers,
    required this.bodyLength,
  });

  final String method;
  final String host;
  final String query;
  final Map<String, String> headers;
  final int bodyLength;
}

/// A synthetic Photos server for one [LibraryCapture]: two months of
/// generated colour thumbnails, an empty index, or a first request that fails.
class LibraryCaptureFixture {
  LibraryCaptureFixture(this.capture);

  final LibraryCapture capture;
  final paths = <String>[];

  /// The query of every timeline request, in order.
  final timelineQueries = <Map<String, String>>[];

  /// Set to answer as a library that holds no video.
  bool noVideos = false;

  bool _matches(String id, Map<String, String> query) {
    if (noVideos && id == _julyVideo) return false;
    if (query['kind'] == 'video') return !noVideos && id == _julyVideo;
    if (query['kind'] == 'photo') return id != _julyVideo;
    return query['view'] != 'favourites' || _julyFavourites.contains(id);
  }

  /// What the app's own public discovery request looked like; it is no Library request, so it is
  /// kept out of [paths].
  final discovery = <LibraryDiscoveryRequest>[];
  var _indexReads = 0;

  late final http.Client client = MockClient(_respond);

  Future<http.Response> _respond(http.Request request) async {
    final path = request.url.path;
    if (path == '/.well-known/stube') {
      discovery.add(
        LibraryDiscoveryRequest(
          method: request.method,
          host: request.url.host,
          query: request.url.query,
          headers: Map.of(request.headers),
          bodyLength: request.bodyBytes.length,
        ),
      );
    } else {
      paths.add(path);
    }
    if (path == '/oauth/token') {
      return _json({
        'access_token': accessToken,
        'refresh_token': refreshToken,
        'expires_in': 3600,
      });
    }
    if (path.startsWith('/api/photos/v1/timeline/buckets')) {
      timelineQueries.add(request.url.queryParameters);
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
                for (final (key, ids, etag) in [
                  ('2026-07', _july, 'july'),
                  ('2026-06', _june, 'june'),
                ])
                  if (ids.any(
                    (id) => _matches(id, request.url.queryParameters),
                  ))
                    {
                      'count': ids
                          .where(
                            (id) => _matches(id, request.url.queryParameters),
                          )
                          .length,
                      'etag': etag,
                      'key': key,
                    },
              ],
      });
    }
    if (path.startsWith('/api/photos/v1/timeline/buckets/')) {
      final key = request.url.pathSegments.last;
      final ids = [
        for (final id in key == '2026-07' ? _july : _june)
          if (_matches(id, request.url.queryParameters)) id,
      ];
      return _json({
        'items': [
          for (var i = 0; i < ids.length; i++)
            {
              'archived': false,
              if (ids[i] == _julyVideo) 'duration_ms': 83000,
              'favourite': _julyFavourites.contains(ids[i]),
              'has_motion': ids[i] == _id(2),
              'id': 'stube:photos:asset:${ids[i]}',
              'kind': ids[i] == _julyVideo ? 'video' : 'photo',
              'taken_local':
                  '$key-${int.parse(ids[i].substring(ids[i].length - 2), radix: 16) % 10 <= 4 ? '05' : '04'}T12:00:00',
              'thumb_v': 'synthetic-v1',
            },
        ],
      });
    }
    if (path.startsWith('/api/photos/v1/assets/') && !path.contains('/thumb')) {
      final id = request.url.pathSegments.last;
      return _json({
        'account_state': {
          'archived': false,
          'favourite': false,
          'hidden': false,
        },
        'camera': {'make': 'Example', 'model': 'Pocket 3'},
        'file_name': 'IMG_2041.HEIC',
        'has_motion': false,
        'height': 3024,
        'width': 4032,
        'id': 'stube:photos:asset:$id',
        'kind': 'photo',
        'media_type': 'image/heic',
        'place': {
          'city': 'Hamburg',
          'country': 'DE',
          'country_name': 'Germany',
        },
        'revision': 1,
        'size': 3214567,
        'source': {'file': 'stube:files:file:$id'},
        'sources': {'description': 'file', 'location': 'file', 'taken': 'file'},
        'state': 'ready',
        'taken_at': '2026-07-05T10:00:00Z',
        'taken_local': '2026-07-05T12:00:00',
      });
    }
    // The pictures are of a viewer without the link action.
    if (path == '/api/v1/authz/check') return _json({'allowed': false});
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

  /// The production app, restored signed in to the synthetic account in [phone], for a person who
  /// reads [language].
  Widget app(Phone phone, {StubeLanguage language = StubeLanguage.english}) =>
      MaterialApp(
        debugShowCheckedModeBanner: false,
        builder: (_, child) =>
            StubeLanguageScope(language: language, child: child!),
        theme:
            (const bool.fromEnvironment('PHOTOS_LIBRARY_EVENING')
                    ? StubeTheme.dark()
                    : StubeTheme.light())
                .copyWith(splashFactory: NoSplash.splashFactory),
        home: AppRoot(
          httpClient: NoNewCounts(client),
          openStorage: phone.open,
          secrets: phone.secrets,
          browser: _NoBrowser(),
          lockTimeout: const Duration(milliseconds: 200),
        ),
      );

  /// Waits until the screen shows what [capture] is about, and fails if it does not.
  ///
  /// Readiness comes in ordered phases: the signed-in shell, then the content, then, for the
  /// photo screens, decoded pictures. Each phase makes its own call to [settle] with its own
  /// 80-pass budget, so startup cannot use up the content and decode budgets, and a
  /// phase that runs out fails here by name instead of passing silently. The trade-off is a
  /// larger worst case: up to 3 x 80 passes for library and compact, 4 x 80 for the viewer
  /// captures (which add a "viewer" phase that waits for the opened photo's preview), and
  /// 2 x 80 for empty and error.
  Future<void> settleScreen(WidgetTester tester) async {
    final watch = Stopwatch()..start();
    Future<void> phase(String name, bool Function() ready) async {
      var passes = 0;
      var met = false;
      await settle(
        tester,
        done: () {
          passes++;
          return met = ready();
        },
      );
      if (met) return;
      fail(
        'Library capture "${capture.screen}" did not reach the "$name" phase in $passes passes: '
        'decoded=${_decodedPictures()}, '
        'loading=${find.byType(StubeLoading).evaluate().isNotEmpty}, '
        'tiles=${find.byType(StubeMediaTile).evaluate().length}, '
        'elapsed=${watch.elapsedMilliseconds} ms',
      );
    }

    final decodes = switch (capture) {
      LibraryCapture.library ||
      LibraryCapture.compact ||
      LibraryCapture.stillViewer ||
      LibraryCapture.stillViewerCompact ||
      LibraryCapture.stillViewerWide ||
      LibraryCapture.info => true,
      LibraryCapture.empty || LibraryCapture.error => false,
    };
    await phase(
      'shell',
      () =>
          find.byType(NavigationBar).evaluate().isNotEmpty ||
          find.byType(NavigationRail).evaluate().isNotEmpty,
    );
    await phase(
      'content',
      () =>
          find.byType(StubeLoading).evaluate().isEmpty &&
          switch (capture) {
            LibraryCapture.library ||
            LibraryCapture.compact ||
            LibraryCapture.stillViewer ||
            LibraryCapture.stillViewerCompact ||
            LibraryCapture.stillViewerWide ||
            LibraryCapture.info =>
              find.byType(StubeMediaTile).evaluate().isNotEmpty,
            LibraryCapture.empty =>
              find.text('No photos yet').evaluate().isNotEmpty,
            LibraryCapture.error => find.text('Retry').evaluate().isNotEmpty,
          },
    );
    if (decodes) {
      // Every built tile has its picture, so no export shows a blank one.
      await phase(
        'decoded',
        () =>
            _decodedPictures() >= find.byType(StubeMediaTile).evaluate().length,
      );
    }
    switch (capture) {
      case LibraryCapture.library ||
          LibraryCapture.compact ||
          LibraryCapture.stillViewer ||
          LibraryCapture.stillViewerCompact ||
          LibraryCapture.stillViewerWide ||
          LibraryCapture.info:
        expect(_decodedPictures(), greaterThanOrEqualTo(3));
        expect(find.text('Retry'), findsNothing);
      case LibraryCapture.empty:
        expect(find.text('No photos yet'), findsOneWidget);
      case LibraryCapture.error:
        expect(find.text('Retry'), findsOneWidget);
    }
    if (capture.opensViewer) {
      final third = tester
          .widget<StubeMediaTile>(find.byType(StubeMediaTile).at(2))
          .item;
      final tile = find.byKey(ValueKey('photos-library-item-${third.id}'));
      await tester.ensureVisible(tile);
      await tester.pump();
      await tester.tap(tile);
      await phase('viewer', _viewerPictureShown);
      expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
      expect(find.text('Photo 3 of 7'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('photos-library-still-reset')),
        findsNothing,
      );
      if (capture == LibraryCapture.info) {
        await tester.tap(find.byTooltip('Photo info'));
        await phase(
          'info',
          () => find.text('IMG_2041.HEIC').evaluate().isNotEmpty,
        );
      }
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
  // The synthetic scene's light shapes take the theme's surface, not a literal colour.
  final paint = ui.Paint()..color = StubeTheme.light().colorScheme.surface;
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
