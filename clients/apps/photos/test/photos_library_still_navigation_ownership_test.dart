import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart' as http_testing;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

PhotosTimelineBucketItem _item(int n) => PhotosTimelineBucketItem.fromJson({
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id':
      'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-'
      '${n.toString().padLeft(12, '0')}',
  'kind': 'photo',
  'taken_local': '2026-04-05T23:30:00',
  'thumb_v': 'revision-$n',
});

StubeProblem _problem(String type, int status) =>
    StubeProblem(type: type, title: 'Synthetic $status', status: status);

const _forbidden = 'urn:stube:problem:forbidden';
const _notFound = 'urn:stube:problem:not-found';
const _unauthenticated = 'urn:stube:problem:unauthenticated';

class _Session extends Fake implements AccountSession {}

/// Answers each preview request on its own completer, keyed by asset id.
class _Client extends Fake implements OwnerAlbumContentsClient {
  final requests = <String>[];
  final _pending = <String, List<Completer<Stream<List<int>>>>>{};

  @override
  bool get endSessionOnAuthenticationFailure => false;

  @override
  Future<Stream<List<int>>> getAssetThumbnail({
    required String assetId,
    required String variant,
    String? version,
    bool Function()? canSendRequest,
    bool Function()? isFresh,
    ThumbnailTransfer? transfer,
  }) {
    requests.add(assetId);
    final held = Completer<Stream<List<int>>>();
    (_pending[assetId] ??= []).add(held);
    return held.future;
  }

  /// The latest request for [item]: an earlier one belongs to a viewer that may
  /// already be gone.
  Completer<Stream<List<int>>> _held(PhotosTimelineBucketItem item) =>
      _pending[item.id]!.removeLast();

  void body(PhotosTimelineBucketItem item) =>
      _held(item).complete(Stream.value(_png));

  void fail(PhotosTimelineBucketItem item, String type, int status) =>
      _held(item).completeError(_problem(type, status));
}

final _png = base64.decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

class _Observer extends NavigatorObserver {
  var pops = 0;
  final removed = <Route<dynamic>>[];
  void Function()? onPop;
  void Function()? onRemove;

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) {
    pops++;
    onPop?.call();
  }

  @override
  void didRemove(Route<dynamic> route, Route<dynamic>? previousRoute) {
    removed.add(route);
    onRemove?.call();
  }
}

/// A viewer route whose closures are rebuilt per item, as the Library does.
class _Host {
  _Host(WidgetTester tester, this.first) : _tester = tester;

  final WidgetTester _tester;
  final PhotosTimelineBucketItem first;
  final client = _Client();
  final observer = _Observer();
  final current = ValueNotifier<PhotosTimelineBucketItem?>(null);
  final ownership = ValueNotifier<int>(0);
  final denied = <String>[];
  final reauthentications = <String>[];
  var retires = 0;
  var retiresAtPop = -1;
  var retiresAtRemove = -1;

  Future<void> open() async {
    await _tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        navigatorObservers: [observer],
        home: const Scaffold(body: Text('Library')),
      ),
    );
    await push();
  }

  /// Opens a viewer on [first], as the Library does, with closures per item.
  Future<void> push() async {
    current.value = first;
    observer.onPop = () => retiresAtPop = retires;
    observer.onRemove = () => retiresAtRemove = retires;
    final route = MaterialPageRoute<void>(
      builder: (_) => ValueListenableBuilder<PhotosTimelineBucketItem?>(
        valueListenable: current,
        builder: (_, item, _) => PhotosLibraryStillPreview(
          session: _Session(),
          item: item!,
          isSessionActive: (_) => true,
          isCurrent: () => current.value == item,
          ownershipChanges: ownership,
          createClient: ({required session, required isCurrent}) => client,
          onAssetDenied: () {
            denied.add(item.id);
            ownership.value++;
          },
          onReauthenticationRequired: () => reauthentications.add(item.id),
          onAutomaticRetire: () => retires++,
          retryDeadline: () => null,
          onRetryAfter: (_) {},
        ),
      ),
    );
    unawaited(
      _tester.state<NavigatorState>(find.byType(Navigator)).push<void>(route),
    );
    await _tester.pump();
    await _tester.pump(const Duration(milliseconds: 400));
  }

  Future<void> moveTo(PhotosTimelineBucketItem item) async {
    current.value = item;
    await _tester.pump();
  }

  /// Delivers the queued microtasks of a response, then builds the result.
  Future<void> deliver() async {
    await _tester.pump();
    await _tester.pump();
  }

  void dispose() {
    current.dispose();
    ownership.dispose();
  }
}

Finder get _viewer => find.byType(PhotosLibraryStillPreview);
Finder get _image => find.byType(Image);

void main() {
  late _Host host;
  final a = _item(1);
  final b = _item(2);
  final c = _item(3);
  final d = _item(4);

  Future<_Host> open(WidgetTester tester) async {
    host = _Host(tester, a);
    addTearDown(host.dispose);
    await host.open();
    return host;
  }

  testWidgets(
    'photos_library_still_automatic_retire_runs_before_pop_and_never_on_manual_back',
    (tester) async {
      await open(tester);
      await tester.tap(find.byTooltip('Back to Library'));
      await tester.pumpAndSettle();
      expect(host.observer.pops, 1);
      expect(host.retires, 0, reason: 'manual Back is not an automatic retire');

      host.retires = 0;
      host.observer.pops = 0;
      await host.push();
      host.ownership.value++;
      await tester.pump();
      expect(host.retires, 1, reason: 'retired synchronously, before the pop');
      await tester.pumpAndSettle();
      expect(host.observer.pops, 1);
      expect(host.retiresAtPop, 1);

      expect(host.client.requests, [a.id, a.id], reason: 'two viewers asked');
      host.client.fail(a, _forbidden, 403);
      await tester.pumpAndSettle();
      expect(host.retires, 1, reason: 'a closed viewer retires only once');

      host.retires = 0;
      await host.push();
      final navigator = tester.state<NavigatorState>(find.byType(Navigator));
      unawaited(
        navigator.push<void>(
          MaterialPageRoute<void>(builder: (_) => const Text('Cover')),
        ),
      );
      await tester.pumpAndSettle();
      host.ownership.value++;
      await tester.pump();
      expect(host.observer.removed, hasLength(1), reason: 'covered: removed');
      expect(host.retiresAtRemove, 1, reason: 'retired before the removal');
      expect(host.retires, 1);
    },
  );

  testWidgets(
    'photos_library_still_automatic_retire_runs_once_when_grid_revocation_races_own_denial',
    (tester) async {
      await open(tester);
      host.client.fail(a, _forbidden, 403);
      await host.deliver();
      expect(host.retires, 1);
      expect(host.retiresAtPop, 1, reason: 'before the own pop');
      host.ownership.value++;
      await tester.pumpAndSettle();
      expect(host.retires, 1);
      expect(host.denied, [a.id]);
      expect(host.observer.pops, 1);
    },
  );

  testWidgets(
    'photos_library_still_a_to_b_denial_quarantines_only_b_and_closes',
    (tester) async {
      await open(tester);
      await host.moveTo(b);
      expect(host.client.requests, [a.id, b.id]);
      host.client.fail(b, _forbidden, 403);
      await host.deliver();
      expect(host.denied, [b.id], reason: 'only the current asset is denied');
      expect(host.retires, 1);
      await tester.pumpAndSettle();
      expect(_viewer, findsNothing);
      expect(host.observer.pops, 1);
    },
  );

  testWidgets('photos_library_still_late_errors_after_navigation_are_inert', (
    tester,
  ) async {
    await open(tester);
    await host.moveTo(b);
    await host.moveTo(c);
    await host.moveTo(d);
    host.client.fail(a, _forbidden, 403);
    host.client.fail(b, _unauthenticated, 401);
    host.client.body(c);
    await host.deliver();
    expect(host.denied, isEmpty);
    expect(host.reauthentications, isEmpty);
    expect(host.retires, 0);
    expect(_image, findsNothing, reason: 'a late body for C never paints');
    host.client.body(d);
    await host.deliver();
    await tester.pump(const Duration(milliseconds: 100));
    expect(_image, findsOneWidget);
    expect(_viewer, findsOneWidget);
    expect(host.observer.pops, 0);
    expect(host.denied, isEmpty);
  });

  testWidgets(
    'photos_library_still_derivative_unavailable_retries_same_preview',
    (tester) async {
      await open(tester);
      await host.moveTo(b);
      host.client.fail(b, 'urn:stube:problem:derivative-unavailable', 404);
      await host.deliver();
      expect(find.text('Retry'), findsOneWidget);
      expect(host.denied, isEmpty);
      await tester.tap(find.text('Retry'));
      await tester.pump();
      expect(host.client.requests, [a.id, b.id, b.id]);
      host.client.body(b);
      await host.deliver();
      await tester.pump(const Duration(milliseconds: 100));
      expect(_image, findsOneWidget);
    },
  );

  testWidgets('photos_library_still_untyped_403_and_404_stay_retryable', (
    tester,
  ) async {
    await open(tester);
    await host.moveTo(b);
    host.client.fail(b, 'about:blank', 403);
    await host.deliver();
    expect(find.text('Retry'), findsOneWidget);
    await tester.tap(find.text('Retry'));
    await tester.pump();
    host.client.fail(b, 'about:blank', 404);
    await host.deliver();
    expect(find.text('Retry'), findsOneWidget);
    expect(host.denied, isEmpty);
    expect(host.retires, 0);
    expect(host.observer.pops, 0);
    expect(host.client.requests, [a.id, b.id, b.id]);
  });

  Future<_Screen> openScreen(
    WidgetTester tester, {
    bool signedOut = false,
  }) async {
    final locks = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-still-ownership'),
    ))!;
    addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
    final screen = _Screen(
      tester,
      await _session(tester, locks, rejectRefresh: signedOut),
    );
    addTearDown(screen.close);
    await screen.open();
    return screen;
  }

  testWidgets(
    'photos_library_still_unauthenticated_after_navigation_closes_without_signing_out',
    (tester) async {
      final screen = await openScreen(tester, signedOut: true);
      await screen.openPreview(a);
      expect(
        screen.driver.debugMoveStillPreview(PhotosLibraryStillDirection.next),
        isTrue,
      );
      await tester.pump();
      await settle(tester, done: () => screen.client.requested(b));
      screen.client.answer(b, 401);
      await settle(tester, done: () => _viewer.evaluate().isEmpty);
      expect(_viewer, findsNothing);
      expect(find.text('Sign in again to view your library.'), findsOneWidget);
      expect(screen.authenticationFailures, 0, reason: 'no sign-out');
      expect(screen.client.requestedIds, [a.id, b.id]);
    },
  );

  for (final status in [403, 404]) {
    testWidgets(
      'photos_library_still_driver_move_then_late_typed_${status}_for_a_is_inert_for_b',
      (tester) async {
        final screen = await openScreen(tester);
        await screen.openPreview(a);
        screen.driver.debugMoveStillPreview(PhotosLibraryStillDirection.next);
        await settle(tester, done: () => screen.client.requested(b));
        screen.client.answer(a, status);
        await settle(tester);
        expect(_viewer, findsOneWidget, reason: 'B stays open and loading');
        expect(screen.observer.pops, 0);
        screen.client.answer(b, 200);
        await settle(tester, done: () => _image.evaluate().isNotEmpty);
        expect(_image, findsOneWidget);
        await tester.tap(find.byTooltip('Back to Library'));
        await tester.pumpAndSettle();
        expect(
          find.byKey(ValueKey('photos-library-item-${a.id}')),
          findsOneWidget,
          reason: 'a late answer for A never quarantines A',
        );
        expect(screen.client.requestedIds, [a.id, b.id]);
      },
    );
  }
}

Future<AccountSession> _session(
  WidgetTester tester,
  Directory locks, {
  required bool rejectRefresh,
}) async {
  final server = serverAt(home);
  final tokenClient = rejectRefresh
      ? http_testing.MockClient(
          (_) async => http.Response(
            jsonEncode({'error': 'invalid_grant'}),
            400,
            headers: const {'content-type': 'application/json'},
          ),
        )
      : silentNetwork();
  final tokens = TokenManager.forAccount(
    server: server.origin,
    accountId: subject,
    secrets: FakeSecrets(),
    httpClient: tokenClient,
    tokenEndpoint: server.metadata!.tokenEndpoint,
    clientId: 'stube-app-photos',
    lockDirectory: locks,
  );
  await tester.runAsync(
    () => tokens.adopt(
      TokenSet(
        accessToken: accessToken,
        refreshToken: refreshToken,
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['photos:read'],
      ),
      SignedInAccount(
        subject: subject,
        sessionId: 'ownership-session',
        household: 'stube:identity:household:h1',
      ),
      server: server.origin,
    ),
  );
  return AccountSession(
    record: AccountRecord(
      server: Uri.parse(home),
      accountId: subject,
      name: 'Synthetic Alex',
    ),
    server: server,
    tokens: tokens,
  );
}

/// Holds each preview request until the test answers it, keyed by asset.
class _HeldHttp extends http.BaseClient {
  final requestedIds = <String>[];
  final _held = <String, Completer<http.StreamedResponse>>{};

  bool requested(PhotosTimelineBucketItem item) =>
      requestedIds.contains(item.id);

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    // Whether the photo may be shared is not a preview: refused and not counted.
    if (request.url.path == '/api/v1/authz/check') {
      return Future.value(
        http.StreamedResponse(
          Stream.value(utf8.encode('{"allowed":false}')),
          200,
        ),
      );
    }
    // Nor is whether faces are recognised.
    if (request.url.path == '/api/photos/v1/status') {
      return Future.value(
        http.StreamedResponse(Stream.value(utf8.encode('{}')), 200),
      );
    }
    final local = request.url.path.split('/assets/').last.split('/').first;
    final id = 'stube:photos:asset:$local';
    requestedIds.add(id);
    return (_held[id] = Completer<http.StreamedResponse>()).future;
  }

  void answer(PhotosTimelineBucketItem item, int status) {
    final problem = switch (status) {
      401 => _unauthenticated,
      403 => _forbidden,
      _ => _notFound,
    };
    _held[item.id]!.complete(
      status == 200
          ? http.StreamedResponse(Stream.value(_png), 200)
          : http.StreamedResponse(
              Stream.value(
                utf8.encode(
                  jsonEncode({
                    'type': problem,
                    'title': 'No',
                    'status': status,
                  }),
                ),
              ),
              status,
              headers: const {'content-type': 'application/problem+json'},
            ),
    );
  }

  @override
  void close() {}
}

class _Screen {
  _Screen(this._tester, this.session);

  final WidgetTester _tester;
  final AccountSession session;
  final client = _HeldHttp();
  final observer = _Observer();
  final driver = PhotosLibraryStillPreviewDriver();
  var authenticationFailures = 0;

  Future<void> open() async {
    final items = [for (var n = 1; n <= 3; n++) _item(n)];
    await _tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        navigatorObservers: [observer],
        home: Scaffold(
          body: PhotosLibraryScreen(
            session: session,
            createLoader: (active) => PhotosLibraryMonthLoader(
              readBuckets: () async => PhotosTimelineBucketList.fromJson({
                'buckets': [
                  {'count': 3, 'etag': 'april', 'key': '2026-04'},
                ],
              }),
              readMonth: (_) async => PhotosTimelineBucketContents.fromJson({
                'items': [
                  for (final item in items)
                    {
                      'archived': false,
                      'favourite': false,
                      'has_motion': false,
                      'id': item.id,
                      'kind': 'photo',
                      'taken_local': item.takenLocal,
                      'thumb_v': item.thumbV,
                    },
                ],
              }),
              isSessionCurrent: () => true,
              refreshGeneration: () => 1,
            ),
            isSessionActive: (_) => true,
            createThumbnailLoader: (active, _) => PhotosLibraryThumbnailLoader(
              accountKey: active.record.accountId,
              fetch: ({
                required assetId,
                required thumbV,
                required transfer,
                required canSendRequest,
              }) async => Stream<List<int>>.value(_png),
            ),
            createPreviewClient: ({required session, required isCurrent}) =>
                OwnerAlbumContentsClient(
                  session: session,
                  httpClient: client,
                  isCurrent: isCurrent,
                  onAuthenticationFailure: (_) async =>
                      authenticationFailures++,
                  endSessionOnAuthenticationFailure: false,
                ),
            stillPreviewDriver: driver,
          ),
        ),
      ),
    );
    await settle(
      _tester,
      done: () => find
          .byKey(ValueKey('photos-library-item-${_item(1).id}'))
          .evaluate()
          .isNotEmpty,
    );
  }

  Future<void> openPreview(PhotosTimelineBucketItem item) async {
    await _tester.tap(find.byKey(ValueKey('photos-library-item-${item.id}')));
    await settle(_tester, done: () => client.requested(item));
  }

  void close() => client.close();
}
