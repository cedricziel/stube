import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'library_session.dart';

/// A 1x1 transparent PNG: a thumbnail body that decodes.
final searchPng = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
);

/// The module-local UUID of the [n]th synthetic asset.
String searchAssetUuid(int n) =>
    '018f0f3e-8b2a-7c11-9a4d-${n.toRadixString(16).padLeft(12, '0')}';

/// One search item of the [n]th synthetic asset.
Map<String, Object?> searchItem(int n, {String? mime = 'image/jpeg'}) => {
  'deep_link': '/photos',
  'icon': 'photo',
  'id': 'stube:photos:asset:${searchAssetUuid(n)}',
  'mime': ?mime,
  'score': 1.0,
  'snippet': '',
  'title': 'Photo $n',
  'type': 'photos/asset',
  'updated_at': '2026-01-01T00:00:00Z',
};

http.Response searchJson(Object body, [int status = 200]) => http.Response(
  jsonEncode(body),
  status,
  headers: {'content-type': 'application/json'},
);

/// A page of the synthetic assets [from] up to but not including [to].
http.Response searchPage(int from, int to, {String? next, String? mime}) =>
    searchJson({
      'facets': <Object?>[],
      'facets_exact': true,
      'items': [
        for (var n = from; n < to; n++)
          searchItem(n, mime: mime ?? 'image/jpeg'),
      ],
      'next_cursor': ?next,
    });

http.Response searchProblem(
  int status,
  String name, {
  Map<String, String> headers = const {},
}) => http.Response(
  jsonEncode({
    'type': 'urn:stube:problem:$name',
    'title': 'Synthetic $name',
    'status': status,
  }),
  status,
  headers: {'content-type': 'application/problem+json', ...headers},
);

/// Where the screen asks whether photos are still being read.
const photosStatusPath = '/api/photos/v1/status';

/// The answer to [photosStatusPath] while photos are, or are no longer, being read.
http.Response searchStatus({required bool reading}) => searchJson({
  'intelligence': {
    'semantic': {'enabled': true, 'reading': reading},
  },
});

/// The household's modules answered for the probe of an empty first page.
http.Response searchModules({required bool photosEnabled}) => searchJson({
  'items': [
    {
      'id': 'photos',
      'enabled': photosEnabled,
      'protocols': <String>[],
      'version': '1',
    },
  ],
});

/// The confirmed snapshot of [identity] that lists `photos/asset`.
DiscoverySnapshot searchConfirmed(
  DiscoveryIdentity identity, {
  List<Object?> sources = const ['photos/asset'],
}) => DiscoverySnapshot(
  identity: identity,
  generation: 1,
  status: DiscoveryStatus.succeeded,
  confirmation: DiscoveryConfirmation(identity, 1),
  capabilities: {
    'search': {'source_types': sources},
  },
);

/// A synthetic account, a transport that records and answers, and the screen over them.
class SearchRig {
  SearchRig._(this.tester, this.locks, this.session);

  final WidgetTester tester;
  final Directory locks;
  final AccountSession session;

  /// Every request the app made, without those in [statuses].
  final seen = <http.Request>[];

  /// The requests for [photosStatusPath], answered by [status].
  final statuses = <http.Request>[];

  /// How a request for [photosStatusPath] is answered.
  Future<http.Response> Function(http.Request request) status = (_) async =>
      searchStatus(reading: false);

  /// How a non-thumbnail request is answered; thumbnails use [thumbnail].
  Future<http.Response> Function(http.Request request) answer = (_) async =>
      searchPage(0, 3);

  /// How a thumbnail request is answered.
  Future<http.Response> Function(http.Request request) thumbnail = (_) async =>
      http.Response.bytes(
        searchPng,
        200,
        headers: {'content-type': 'image/png'},
      );

  /// How a `preview` request is answered; the preview is its own route, apart from [thumbnail].
  Future<http.Response> Function(http.Request request) preview = (_) async =>
      http.Response.bytes(
        searchPng,
        200,
        headers: {'content-type': 'image/png'},
      );

  DiscoverySnapshot? _snapshot;
  final snapshots = StreamController<DiscoverySnapshot>.broadcast(sync: true);
  var retries = 0;

  /// The app's availability gate, as the screen reads it.
  final gate = PhotosSearchGate();

  /// A confirming foreground return, as the app announces it to the open screen.
  final foreground = StreamController<void>.broadcast(sync: true);

  /// A foreground return beginning, as the app announces it to the open screen before any
  /// discovery result: the screen clears at once.
  final foregroundStart = StreamController<void>.broadcast(sync: true);

  /// Whether the account session is still the active one; false makes a call stale.
  var current = true;
  var reauthentications = 0;
  var thumbsActive = 0;
  var thumbsMax = 0;

  /// The client's generation as the screen read it last.
  int? generationSeen;

  DiscoveryIdentity get identity => DiscoveryIdentity(
    origin: session.server.origin,
    accountKey: session.record.accountKey,
  );

  DiscoverySnapshot get snapshot => _snapshot ??= searchConfirmed(identity);

  /// Makes [next] the coordinator's answer and tells the screen.
  void publish(DiscoverySnapshot next) {
    _snapshot = next;
    snapshots.add(next);
  }

  static Future<SearchRig> open(WidgetTester tester) async {
    final locks = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-search-rig'),
    ))!;
    final session = await librarySession(
      tester,
      locks,
      tokenClient: MockClient(
        (_) async => searchJson({
          'access_token': 'refreshed-token',
          'refresh_token': 'rotated-token',
          'expires_in': 3600,
        }),
      ),
    );
    return SearchRig._(tester, locks, session);
  }

  Iterable<http.Request> get searches =>
      seen.where((r) => r.url.path == '/api/v1/search');

  Iterable<http.Request> get thumbs =>
      seen.where((r) => r.url.path.endsWith('/thumbnail/thumb'));

  /// Every `preview` request, whatever the asset.
  Iterable<http.Request> get previews =>
      seen.where((r) => r.url.path.endsWith('/thumbnail/preview'));

  http.Client _client() => MockClient((request) async {
    if (request.url.path == photosStatusPath) {
      statuses.add(request);
      return status(request);
    }
    seen.add(request);
    if (request.url.path.endsWith('/thumbnail/preview')) {
      return preview(request);
    }
    if (request.url.path.contains('thumb')) {
      thumbsActive++;
      if (thumbsActive > thumbsMax) thumbsMax = thumbsActive;
      try {
        return await thumbnail(request);
      } finally {
        thumbsActive--;
      }
    }
    return answer(request);
  });

  late final http.Client client = _client();

  /// What the screen needs to show albums, over the rig's transport and session.
  PhotosSearchAlbumsHost albumsHost() => PhotosSearchAlbumsHost(
    session: session,
    httpClient: client,
    isSessionActive: (_) => current,
    onAuthenticationFailure: (_) async {},
    retryDeadline: (_) => null,
    onRetryAfter: (_, _) {},
  );

  Widget screen({
    bool albums = false,
    int? pushedGeneration,
    DateTime Function()? now,
    VoidCallback? onReauthenticate,
    Future<void> Function()? onRetryAvailability,
    ThemeData? theme,
    double textScale = 1,
    bool use24Hour = false,
    StubeLanguage language = StubeLanguage.english,
  }) => StubeLanguageScope(
    language: language,
    chosen: language,
    child: MaterialApp(
      theme: theme ?? StubeTheme.light(),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(
          textScaler: TextScaler.linear(textScale),
          alwaysUse24HourFormat: use24Hour,
        ),
        child: child!,
      ),
      home: StubeTranslated(
        child: PhotosSearchScreen(
          accountKey: session.record.accountId,
          session: session,
          createVideoClient: ({required session, required isCurrent}) =>
              OwnerAlbumContentsClient(
                session: session,
                httpClient: client,
                isCurrent: isCurrent,
                onAuthenticationFailure: (_) async {},
                endSessionOnAuthenticationFailure: false,
              ),
          identity: identity,
          snapshot: () => snapshot,
          snapshots: snapshots.stream,
          foregroundStarted: foregroundStart.stream,
          foregroundConfirmed: foreground.stream,
          gate: gate,
          albums: albums ? albumsHost() : null,
          now: now,
          createClient: (generation) => PhotosSearchClient(
            session: session,
            httpClient: client,
            isCurrent: () => current,
            searchGeneration: () {
              generationSeen = generation();
              return generationSeen!;
            },
            snapshot: () => snapshot,
          ),
          onRetryAvailability:
              onRetryAvailability ??
              () async {
                retries++;
              },
          onReauthenticate: onReauthenticate ?? () => reauthentications++,
        ),
      ),
    ),
  );

  Future<void> pump({
    bool albums = false,
    ThemeData? theme,
    DateTime Function()? now,
    VoidCallback? onReauthenticate,
    Future<void> Function()? onRetryAvailability,
    double textScale = 1,
    bool use24Hour = false,
    Size size = const Size(390, 844),
    StubeLanguage language = StubeLanguage.english,
  }) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      screen(
        albums: albums,
        theme: theme,
        now: now,
        onReauthenticate: onReauthenticate,
        onRetryAvailability: onRetryAvailability,
        textScale: textScale,
        use24Hour: use24Hour,
        language: language,
      ),
    );
  }

  /// Types [text] and presses Enter, then lets the answers arrive.
  Future<void> submit(String text, {Finder? until}) async {
    await tester.enterText(find.byType(TextField), text);
    await tester.testTextInput.receiveAction(TextInputAction.search);
    await settle(until: until);
  }

  /// Lets answered requests, decoded images and rebuilds complete.
  ///
  /// With [until], keeps waiting, in real time, for something that needs the token manager's file
  /// locks, such as the refresh a 401 starts.
  Future<void> settle({Finder? until}) async {
    for (var i = 0; i < (until == null ? 6 : 80); i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump(const Duration(milliseconds: 50));
      if (until != null && until.evaluate().isNotEmpty) return;
    }
  }

  /// Waits, in real time, for [done] and fails loudly if it never holds: a wait on a real signal,
  /// not on a count of frames.
  Future<void> until(bool Function() done, String what) async {
    for (var i = 0; i < 200; i++) {
      if (done()) return;
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump(const Duration(milliseconds: 20));
    }
    fail('timed out waiting for $what');
  }

  /// A controller over a client that reads its generation, with the rig's snapshot and transport.
  PhotosSearchController controller({DateTime Function()? now}) {
    late final PhotosSearchController controller;
    final client = PhotosSearchClient(
      session: session,
      httpClient: this.client,
      isCurrent: () => current,
      searchGeneration: () => controller.generation,
      snapshot: () => snapshot,
    );
    controller = PhotosSearchController(client: client, now: now);
    addTearDown(controller.dispose);
    return controller;
  }

  Future<void> dispose() async {
    unawaited(snapshots.close());
    unawaited(foreground.close());
    unawaited(foregroundStart.close());
    gate.dispose();
    client.close();
    await locks.delete(recursive: true);
  }
}
