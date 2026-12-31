import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/stuck_notice.dart' show MethodChannelStuckNotice;
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'app_fixture.dart';
import 'library_capture_fixture.dart';
import 'search_rig.dart';
import 'search_session.dart';

/// The states of the search screen that the guide shows.
enum SearchCaptureState {
  idle('idle'),
  results('results'),
  albums('albums'),
  noMatches('no-matches'),
  denied('denied'),
  preview('preview'),
  cannotConfirm('cannot-confirm'),
  turnedOff('turned-off'),
  notAvailable('not-available'),
  foregroundReturn('foreground-return');

  const SearchCaptureState(this.slug);

  final String slug;
}

/// One captured screen: a state at a size, in the Day or the Evening theme.
class SearchCapture {
  const SearchCapture(
    this.state, {
    this.compact = false,
    this.evening = false,
    this.largeText = false,
  });

  final SearchCaptureState state;

  /// 320 by 568 logical pixels at twice the text size; the narrowest phone with the largest
  /// setting the layout is held to.
  final bool largeText;

  /// The text scale the capture is rendered at.
  double get textScale => largeText ? 2 : 1;

  /// 320 by 480 logical pixels, a short phone; otherwise 390 by 844.
  final bool compact;

  /// The dark theme; otherwise the light one.
  final bool evening;

  Size get size => largeText
      ? const Size(320, 568)
      : compact
      ? const Size(320, 480)
      : const Size(390, 844);

  /// The name the exporter takes and the image file carries.
  String get screen =>
      'search-${state.slug}${compact ? '-320-short' : ''}'
      '${largeText ? '-320-large-text' : ''}'
      '${evening ? '-evening' : ''}';

  /// Every state at 390dp and at 320dp short, in Day, and at 390dp in Evening.
  static final all = [
    for (final state in SearchCaptureState.values) ...[
      SearchCapture(state),
      SearchCapture(state, compact: true),
      SearchCapture(state, evening: true),
    ],
    const SearchCapture(SearchCaptureState.albums, largeText: true),
    const SearchCapture(
      SearchCaptureState.albums,
      largeText: true,
      evening: true,
    ),
  ];

  static SearchCapture? named(String screen) {
    for (final capture in all) {
      if (capture.screen == screen) return capture;
    }
    return null;
  }
}

/// The `Retry-After` of the held state, in seconds.
const _heldSeconds = 600;

/// Every synthetic asset the search captures can show: photos 0 to 5.
final syntheticSearchAssets = {for (var n = 0; n < 6; n++) searchAssetUuid(n)};

/// The words typed in a capture, all synthetic.
const syntheticQueries = {'sunset', 'zebra', 'summer'};

final _thumbs = <int, Uint8List>{};
final _previews = <int, Uint8List>{};

int _colourOf(String path) {
  final id = RegExp(r'assets/([^/]+)/thumbnail').firstMatch(path)!.group(1)!;
  final n = int.parse(id.substring(id.length - 12), radix: 16);
  return n % syntheticPalette.length;
}

/// The signed-in app, driven to one [SearchCapture] over a synthetic server.
class SearchCaptureScene {
  SearchCaptureScene(this.app, this.capture);

  final SignedInSearch app;
  final SearchCapture capture;

  /// The platform channels the app used.
  final channels = <String>[];

  /// What the channel of the stuck notice was asked: it can also prompt for notifications.
  final stuckAsked = <String>[];

  SearchNet get net => app.net;

  Completer<void>? _hold;

  /// Lets a held discovery answer and run out, so no timer outlives the test.
  Future<void> release(WidgetTester tester) async {
    final hold = _hold;
    if (hold == null) return;
    _hold = null;
    net.discoveryHold = null;
    hold.complete();
    await elapse(tester);
    await app.frames(tester);
  }

  Future<void> show(
    WidgetTester tester, {
    double pixelRatio = 1,
    Widget Function(Widget app)? wrap,
  }) async {
    tester.platformDispatcher.textScaleFactorTestValue = capture.textScale;
    // The shipped app is the one on screen; only its debug-only banner is left out of a capture.
    WidgetsApp.debugAllowBannerOverride = false;
    addTearDown(() => WidgetsApp.debugAllowBannerOverride = true);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.allMessagesHandler = (channel, handler, message) async {
      channels.add(channel);
      if (channel == MethodChannelStuckNotice.channelName) {
        stuckAsked.add(
          const StandardMethodCodec().decodeMethodCall(message).method,
        );
      }
      return handler?.call(message);
    };
    addTearDown(() => messenger.allMessagesHandler = null);

    await real(tester, () async {
      for (var colour = 0; colour < syntheticPalette.length; colour++) {
        _thumbs[colour] ??= await renderSyntheticPicture(
          syntheticPalette[colour],
          64,
        );
        _previews[colour] ??= await renderSyntheticPicture(
          syntheticPalette[colour],
          512,
        );
      }
    });
    http.Response picture(Map<int, Uint8List> from, http.Request request) =>
        http.Response.bytes(
          from[_colourOf(request.url.path)]!,
          200,
          headers: {'content-type': 'image/png'},
        );
    net.thumbnailAnswer = (request) async => picture(_thumbs, request);
    net.previewAnswer = (request) async => picture(_previews, request);
    net.photosEnabled = capture.state != SearchCaptureState.turnedOff;
    if (capture.state == SearchCaptureState.albums) _syntheticAlbums(net);
    app.clock = DateTime.utc(2026, 7, 5, 12);
    await app.open(
      tester,
      size: capture.size,
      pixelRatio: pixelRatio,
      themeMode: capture.evening ? ThemeMode.dark : ThemeMode.light,
      wrap: wrap,
    );
    await app.openSearch(tester);
    switch (capture.state) {
      case SearchCaptureState.idle:
        break;
      case SearchCaptureState.results:
        await _results(tester);
      case SearchCaptureState.albums:
        net.searchAnswer = (_) async => searchPage(0, 6);
        await app.search(tester, 'summer');
        await settle(
          tester,
          done: () =>
              decodedPictures() >=
              (capture.largeText || capture.compact ? 2 : 4),
        );
      case SearchCaptureState.noMatches:
        net.searchAnswer = (_) async => searchPage(0, 0);
        await app.search(tester, 'zebra');
      case SearchCaptureState.turnedOff:
        net.searchAnswer = (_) async => searchPage(0, 0);
        await app.search(tester, 'zebra');
      case SearchCaptureState.denied:
        net.searchAnswer = (_) async => http.Response(
          jsonEncode({
            'type': 'urn:stube:problem:forbidden',
            'title': 'Forbidden',
            'status': 403,
            'detail':
                'You do not have access to search photos in this household.',
          }),
          403,
          headers: {'content-type': 'application/problem+json'},
        );
        await app.search(tester, 'sunset');
      case SearchCaptureState.preview:
        await _results(tester);
        await tester.tap(find.byType(StubeMediaTile).at(2));
        await app.frames(tester);
        await settle(tester, done: _previewShown);
      case SearchCaptureState.notAvailable:
        net.outcome('unlisted');
        await app.foreground(tester);
        await app.frames(tester);
      case SearchCaptureState.cannotConfirm:
        await app.holdOrigin(tester, seconds: _heldSeconds);
        await app.foreground(tester);
        await app.frames(tester);
      case SearchCaptureState.foregroundReturn:
        await _results(tester);
        _hold = net.discoveryHold = Completer<void>();
        await app.foreground(tester);
        await app.frames(tester);
        // Part way round a turn, so the spinner shows an arc.
        await tester.pump(const Duration(milliseconds: 400));
    }
  }

  Future<void> _results(WidgetTester tester) async {
    net.searchAnswer = (_) async => searchPage(0, 6);
    await app.search(tester, 'sunset');
    await settle(tester, done: () => decodedPictures() >= 3);
  }

  /// Fails with the screen's state named when the state is not what [capture] is about.
  void expectState(WidgetTester tester) {
    switch (capture.state) {
      case SearchCaptureState.idle:
        expect(find.text('Search your photos'), findsOneWidget);
      case SearchCaptureState.results:
        expect(find.text('Results for “sunset”'), findsOneWidget);
        expect(find.byType(StubeMediaTile), findsNWidgets(6));
        expect(decodedPictures(), greaterThanOrEqualTo(3));
      case SearchCaptureState.albums:
        expect(find.text('Albums'), findsOneWidget);
        expect(find.byType(PhotosAlbumRow), findsNWidgets(3));
        expect(find.text('Show all albums (4)'), findsOneWidget);
        // On a short screen, or at twice the text size, the albums fill it and the photos are
        // below them.
        if (!capture.largeText && !capture.compact) {
          expect(find.byType(StubeMediaTile), findsWidgets);
        }
        expect(
          decodedPictures(),
          greaterThanOrEqualTo(capture.largeText || capture.compact ? 2 : 4),
        );
      case SearchCaptureState.noMatches:
        expect(
          find.text('No photos found in these search results.'),
          findsOneWidget,
        );
      case SearchCaptureState.turnedOff:
        expect(find.text('Photos is turned off'), findsOneWidget);
      case SearchCaptureState.denied:
        expect(find.byType(StubeProblemView), findsOneWidget);
      case SearchCaptureState.preview:
        expect(find.byType(PhotosSearchStillPreview), findsOneWidget);
        expect(_previewShown(), isTrue);
      case SearchCaptureState.notAvailable:
        expect(
          find.text("Search isn't available on this server right now"),
          findsOneWidget,
        );
      case SearchCaptureState.cannotConfirm:
        expect(
          find.text("Can't check whether search is available"),
          findsOneWidget,
        );
        expect(find.textContaining('Try again after'), findsOneWidget);
      case SearchCaptureState.foregroundReturn:
        expect(find.text('Checking search'), findsOneWidget);
        expect(find.byType(StubeMediaTile), findsNothing);
    }
  }
}

bool _previewShown() => find
    .descendant(
      of: find.byType(PhotosSearchStillPreview),
      matching: find.byType(RawImage),
    )
    .evaluate()
    .any((element) => (element.widget as RawImage).image != null);

/// How many decoded pictures are on screen.
int decodedPictures() => find
    .byType(RawImage)
    .evaluate()
    .where((element) => (element.widget as RawImage).image != null)
    .length;

/// The synthetic albums of the albums capture: two with a cover, one without, one of them
/// shared by Alex, and a fourth that stays behind `Show all albums`.
const syntheticAlbumTitles = {
  'Summer on the coast',
  'Summer picnic',
  'Summer birthday',
  'Summer lights',
};

void _syntheticAlbums(SearchNet net) {
  net.sources = const ['photos/asset', 'photos/album'];
  const alex = 'stube:core:account:00000000-0000-7000-8000-00000000a1e3';
  String album(int n) => '00000000-0000-7000-8000-0000000000a$n';
  Map<String, Object?> summary(
    int n,
    String title,
    int count, {
    int? cover,
    bool shared = false,
  }) => {
    'count': count,
    'cover': ?(cover == null
        ? null
        : 'stube:photos:asset:${searchAssetUuid(cover)}'),
    'description': '',
    'id': album(n),
    'owner': shared
        ? alex
        : 'stube:core:account:00000000-0000-7000-8000-0000000000b0',
    'role': shared ? 'viewer' : 'owner',
    'shared': shared,
    'title': title,
    'updated_at': '2026-07-01T00:00:00Z',
  };
  final owned = [
    summary(1, 'Summer on the coast', 24, cover: 0),
    summary(3, 'Summer birthday', 1),
    summary(4, 'Summer lights', 5, cover: 2),
  ];
  final shared = [summary(2, 'Summer picnic', 8, cover: 1, shared: true)];
  Map<String, Object?> hit(int n, String title) => {
    'deep_link': '/photos/album/${album(n)}',
    'icon': 'photos',
    'id': 'stube:photos:album:${album(n)}',
    'score': 1.0,
    'snippet': '',
    'title': title,
    'type': 'photos/album',
    'updated_at': '2026-07-01T00:00:00Z',
  };
  http.Response json(Object body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );
  net.albumsAnswer = (request) async {
    switch (request.url.path) {
      case '/api/photos/v1/albums':
        return json({
          'items': request.url.queryParameters['filter'] == 'shared'
              ? shared
              : owned,
        });
      case '/api/v1/household/members':
        return json({
          'items': [
            {
              'id': alex,
              'username': 'alex',
              'display_name': 'Alex',
              'email': null,
              'role': 'owner',
            },
          ],
        });
      default:
        return json({
          'facets': <Object?>[],
          'facets_exact': true,
          'items': [
            hit(1, 'Summer on the coast'),
            hit(2, 'Summer picnic'),
            hit(3, 'Summer birthday'),
            hit(4, 'Summer lights'),
          ],
        });
    }
  };
}
