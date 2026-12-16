import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/app_root.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'app_fixture.dart';

/// The production Library screens that are exported and asserted together.
enum LibraryCapture {
  library('library', Size(390, 844)),
  compact('library-320-short', Size(320, 480)),
  empty('library-empty', Size(390, 844)),
  error('library-error', Size(390, 844));

  const LibraryCapture(this.screen, this.size);

  final String screen;
  final Size size;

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
      _pictures[colour] ??= await _render(_palette[colour]);
    }
  });

  /// The production app, restored signed in to the synthetic account in [phone].
  Widget app(Phone phone) => MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: StubeTheme.light(),
    home: AppRoot(
      httpClient: client,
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
  /// larger worst case: up to 3 x 80 passes for library and compact, and 2 x 80 for empty and
  /// error.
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

    final decodes =
        capture == LibraryCapture.library || capture == LibraryCapture.compact;
    await phase(
      'shell',
      () => find.byType(NavigationBar).evaluate().isNotEmpty,
    );
    await phase(
      'content',
      () =>
          find.byType(StubeLoading).evaluate().isEmpty &&
          switch (capture) {
            LibraryCapture.library || LibraryCapture.compact =>
              find.byType(StubeMediaTile).evaluate().isNotEmpty,
            LibraryCapture.empty =>
              find.text('No photos yet').evaluate().isNotEmpty,
            LibraryCapture.error => find.text('Retry').evaluate().isNotEmpty,
          },
    );
    if (decodes) await phase('decoded', () => _decodedPictures() >= 3);
    switch (capture) {
      case LibraryCapture.library || LibraryCapture.compact:
        expect(_decodedPictures(), greaterThanOrEqualTo(3));
        expect(find.text('Retry'), findsNothing);
      case LibraryCapture.empty:
        expect(find.text('No photos yet'), findsOneWidget);
      case LibraryCapture.error:
        expect(find.text('Retry'), findsOneWidget);
    }
  }
}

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

Uint8List _thumbnail(String path) {
  final id = RegExp(r'assets/([^/]+)/thumbnail').firstMatch(path)!.group(1)!;
  final index = int.parse(id.substring(id.length - 12), radix: 16);
  return _pictures[index % _palette.length]!;
}

Future<Uint8List> _render(int colour) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder)
    ..drawColor(ui.Color(colour), ui.BlendMode.src);
  final paint = ui.Paint()..color = const ui.Color(0xfff5e6ca);
  canvas
    ..drawCircle(const ui.Offset(22, 24), 12, paint)
    ..drawRect(const ui.Rect.fromLTWH(34, 30, 22, 25), paint);
  final picture = recorder.endRecording();
  final image = await picture.toImage(64, 64);
  final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
  image.dispose();
  picture.dispose();
  return bytes!.buffer.asUint8List();
}
