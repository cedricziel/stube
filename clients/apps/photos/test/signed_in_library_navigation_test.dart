import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' show Tristate;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/app_fixture.dart';
import 'support/identity_fixture.dart';
import 'support/vertical_scrollable.dart';

const _secondServer = 'https://second.example.org';

// The album filter also scrolls horizontally inside the list.
Finder _albumListScroll() => find.descendant(
  of: find.byKey(const PageStorageKey<String>('owner-albums-scroll')),
  matching: find.byWidgetPredicate(
    (widget) =>
        widget is Scrollable && widget.axisDirection == AxisDirection.down,
    description: 'vertical album list',
  ),
);

class _AppFixture {
  const _AppFixture(this.phone, this.alex, this.bea);

  final Phone phone;
  final AccountSession alex;
  final AccountSession bea;
}

class _Sessions extends AccountSessions {
  _Sessions(Directory base, SecretStore secrets, this.sessions)
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
      );

  final List<AccountSession> sessions;
  String? failRestoreAccount;
  var signOutCalls = 0;
  Completer<void>? adoptionGate;
  Completer<void>? commitAcceptedGate;
  Completer<void>? commitAccepted;
  var adoptionCalls = 0;
  var adoptionReturns = 0;

  @override
  Future<SignOutOutcome> signOut(AccountSession session) async {
    signOutCalls++;
    sessions.removeWhere(
      (candidate) => candidate.record.accountKey == session.record.accountKey,
    );
    return const AccountSignedOut(revoked: true);
  }

  @override
  Future<RestoreResult> restore(List<Server> servers) async =>
      RestoreResult(sessions: sessions);

  @override
  Future<RestoreResult> restoreAccount(
    String accountKey,
    List<Server> servers,
  ) async {
    if (accountKey == failRestoreAccount) {
      return RestoreResult(storage: RestoreStorage.unreadable);
    }
    return RestoreResult(
      sessions: [
        for (final session in sessions)
          if (session.record.accountKey == accountKey) session,
      ],
    );
  }

  @override
  Future<AdoptResult> adopt(
    Server server,
    SignInSucceeded result, {
    bool Function()? isCurrent,
    FutureOr<void> Function()? onCommitAccepted,
  }) async {
    adoptionCalls++;
    await adoptionGate?.future;
    if (isCurrent?.call() == false) {
      adoptionReturns++;
      return const AdoptFailed(AdoptFailure.abandoned);
    }
    final outcome = await super.adopt(
      server,
      result,
      isCurrent: isCurrent,
      onCommitAccepted: () async {
        await onCommitAccepted?.call();
        final accepted = commitAccepted;
        if (accepted != null && !accepted.isCompleted) accepted.complete();
        await commitAcceptedGate?.future;
      },
    );
    adoptionReturns++;
    return outcome;
  }
}

class _CountingNavigatorObserver extends NavigatorObserver {
  var pushes = 0;
  var pops = 0;
  var removes = 0;

  @override
  void didPush(Route<dynamic> route, Route<dynamic>? previousRoute) {
    pushes++;
  }

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) {
    pops++;
  }

  @override
  void didRemove(Route<dynamic> route, Route<dynamic>? previousRoute) {
    removes++;
  }
}

/// The app's own public discovery requests, kept apart from the Library requests the tests count.
final _discovery = <http.Request>[];

/// Records a Library request in [requests] and a discovery request in [_discovery].
void _record(List<http.Request> requests, http.Request request) =>
    (request.url.path == '/.well-known/stube' ? _discovery : requests).add(
      request,
    );

/// Discovery is public: a plain GET of the one path, with no credentials, query or body.
void _expectPublicDiscovery() {
  for (final request in _discovery) {
    expect(request.method, 'GET');
    expect(request.url.path, '/.well-known/stube');
    expect(request.url.query, isEmpty);
    expect(request.bodyBytes, isEmpty);
    expect(
      request.headers.keys.map((name) => name.toLowerCase()),
      everyElement(isNot(anyOf('authorization', 'cookie'))),
    );
  }
}

/// Discovery went only to [origins], as many as the app's own bindings and returns asked for.
void _expectDiscoveryOrigins(Set<String> origins) {
  expect(_discovery, isNotEmpty);
  expect({for (final request in _discovery) request.url.origin}, origins);
}

final _shownSecondServer = _secondServer.replaceFirst('https://', '');

void main() {
  setUp(_discovery.clear);
  tearDown(_expectPublicDiscovery);

  testWidgets(
    'signed_in_default_loads_unalbumed_library_and_refreshes_on_return',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final fixture = await _phone(tester);
      const julyAsset =
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneAsset =
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      const juneReplacement =
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4e7';
      final requests = <http.Request>[];
      final heldReturn = Completer<http.Response>();
      var indexReads = 0;
      var juneReads = 0;
      final client = MockClient((request) async {
        _record(requests, request);
        if (request.url.path == '/api/photos/v1/timeline/buckets') {
          indexReads++;
          if (indexReads == 2) return heldReturn.future;
          return http.Response(
            jsonEncode({
              'buckets': [
                {'count': 1, 'etag': 'july', 'key': '2026-07'},
                {'count': 1, 'etag': 'june', 'key': '2026-06'},
              ],
            }),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        if (request.url.path.startsWith('/api/photos/v1/timeline/buckets/')) {
          final key = request.url.pathSegments.last;
          final id = key == '2026-07'
              ? julyAsset
              : ++juneReads == 1
              ? juneAsset
              : juneReplacement;
          return http.Response(
            jsonEncode({
              'items': [
                {
                  'archived': false,
                  'favourite': false,
                  'has_motion': false,
                  'id': id,
                  'kind': 'photo',
                  'taken_local': '$key-05T23:30:00',
                  'thumb_v': 'v1',
                },
              ],
            }),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        if (request.url.path.endsWith('/thumbnail/thumb')) {
          return http.Response(
            jsonEncode({
              'type': 'urn:stube:problem:unavailable',
              'title': 'Try again',
              'status': 503,
            }),
            503,
            headers: {'content-type': 'application/problem+json'},
          );
        }
        if (request.url.path == '/api/photos/v1/albums') {
          return http.Response(
            jsonEncode({'items': <Object>[], 'next_cursor': null}),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        return http.Response('{}', 404);
      });
      await _start(tester, fixture, client);

      await settle(
        tester,
        done: () => find.byType(StubeMediaTile).evaluate().isNotEmpty,
      );
      expect(find.byType(PhotosLibraryNavigation), findsOneWidget);
      expect(find.byType(PhotosLibraryScreen), findsOneWidget);
      expect(
        tester
            .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
            .any((tile) => tile.item.id == julyAsset),
        isTrue,
        reason: 'timeline items include assets that are not in an album',
      );
      expect(indexReads, 1);
      expect(
        requests.where((request) => request.url.path.endsWith('/albums')),
        isEmpty,
        reason: 'Library loads independently of the Albums destination',
      );

      final libraryState = tester.state(find.byType(PhotosLibraryScreen));
      await settle(
        tester,
        done: () => tester
            .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
            .any((tile) => tile.item.id == juneAsset),
      );
      expect(indexReads, 1);
      expect(find.text('June 2026'), findsOneWidget);

      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      expect(
        find.byKey(
          ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
        ),
        findsOneWidget,
      );
      await tester.tap(find.byType(BackButton));
      await tester.pumpAndSettle();
      expect(indexReads, 1, reason: 'account-picker rebuilds are not returns');

      await tester.tap(find.bySemanticsLabel(RegExp(r'^Albums\nTab ')));
      await tester.pump();
      expect(find.bySemanticsLabel('Albums\nTab 2 of 2'), findsOneWidget);
      expect(indexReads, 1, reason: 'opening Albums does not refresh Library');
      expect(
        tester.state(find.byType(PhotosLibraryScreen, skipOffstage: false)),
        same(libraryState),
        reason: 'switching to Albums keeps the same Library, loaded',
      );

      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.pump(const Duration(milliseconds: 100));
      expect(indexReads, 1, reason: 'a hidden Library does no resume refresh');

      await tester.tap(find.bySemanticsLabel(RegExp(r'^Library\nTab ')));
      await tester.pump();
      await settle(tester, done: () => indexReads == 2);
      expect(indexReads, 2, reason: 'one initial and one return index read');
      heldReturn.complete(
        http.Response(
          jsonEncode({
            'buckets': [
              {'count': 1, 'etag': 'july', 'key': '2026-07'},
              {'count': 1, 'etag': 'june', 'key': '2026-06'},
            ],
          }),
          200,
          headers: {'content-type': 'application/json'},
        ),
      );
      await settle(
        tester,
        done: () => find.text('June 2026').evaluate().isNotEmpty,
      );
      await tester.pumpAndSettle();
      expect(indexReads, 2, reason: 'returning to Library revalidates once');
      expect(find.byType(StubeMediaTile), findsWidgets);
      final shown = tester
          .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
          .map((tile) => tile.item.id);
      expect(shown, contains(juneReplacement));
      expect(shown, isNot(contains(juneAsset)), reason: 'no old photo remains');
      expect(
        tester.state(find.byType(PhotosLibraryScreen)),
        same(libraryState),
        reason: 'returning to Library revalidates the same screen',
      );
      expect(
        requests.every(
          (request) =>
              request.headers['authorization'] == 'Bearer $accessToken',
        ),
        isTrue,
        reason: 'all Photos surfaces use the active session and shared client',
      );
      expect(find.text('Library for Alex'), findsNothing);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await settle(tester, done: () => indexReads == 3);
      expect(
        indexReads,
        3,
        reason: 'a visible Library still refreshes on resume',
      );
      _expectDiscoveryOrigins({home});
      client.close();
    },
  );

  testWidgets(
    'hidden_library_discards_late_month_without_thumbnail_demand_then_recovers',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final heldMonth = Completer<http.Response>();
      final monthStarted = Completer<void>();
      const asset = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      var indexReads = 0;
      var monthReads = 0;
      var thumbnailReads = 0;
      final fixture = await _phone(tester);
      final client = MockClient((request) async {
        if (request.url.path == '/api/photos/v1/timeline/buckets') {
          indexReads++;
          return http.Response(
            jsonEncode({
              'buckets': [
                {'count': 1, 'etag': 'july', 'key': '2026-07'},
              ],
            }),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        if (request.url.path == '/api/photos/v1/timeline/buckets/2026-07') {
          monthReads++;
          if (monthReads == 1) {
            monthStarted.complete();
            return heldMonth.future;
          }
          return http.Response(
            jsonEncode({
              'items': [
                {
                  'archived': false,
                  'favourite': false,
                  'has_motion': false,
                  'id': asset,
                  'kind': 'photo',
                  'taken_local': '2026-07-05T23:30:00',
                  'thumb_v': 'v1',
                },
              ],
            }),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        if (request.url.path.endsWith('/thumbnail/thumb')) {
          thumbnailReads++;
          return http.Response('{}', 503);
        }
        return http.Response('{}', 404);
      });
      await _start(tester, fixture, client);
      await tester.runAsync(
        () => monthStarted.future.timeout(const Duration(seconds: 2)),
      );

      await _selectDestination(tester, 'Albums');
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.pump(const Duration(milliseconds: 100));
      expect(indexReads, 1, reason: 'resume while hidden must not read');
      heldMonth.complete(
        http.Response(
          jsonEncode({
            'items': [
              {
                'archived': false,
                'favourite': false,
                'has_motion': false,
                'id': asset,
                'kind': 'photo',
                'taken_local': '2026-07-05T23:30:00',
                'thumb_v': 'v1',
              },
            ],
          }),
          200,
          headers: {'content-type': 'application/json'},
        ),
      );
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 50)),
      );
      await tester.pump();
      expect(
        indexReads,
        1,
        reason: 'late hidden response must not restart reads',
      );
      expect(
        thumbnailReads,
        0,
        reason: 'late hidden month must not demand bytes',
      );

      await _selectDestination(tester, 'Library');
      await settle(tester, done: () => thumbnailReads == 1);
      expect(indexReads, 2);
      expect(monthReads, 2);
      expect(
        thumbnailReads,
        1,
        reason: 'visible return reloads and demands once',
      );
      client.close();
    },
  );

  testWidgets(
    'signed_in_library_shows_an_older_month_past_empty_ones_without_a_step',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final fixture = await _phone(tester);
      const marchAsset =
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
      var indexReads = 0;
      final monthReads = <String, int>{};
      final client = MockClient((request) async {
        if (request.url.path == '/api/photos/v1/timeline/buckets') {
          indexReads++;
          return http.Response(
            jsonEncode({
              'buckets': [
                for (final key in [
                  '2026-07',
                  '2026-06',
                  '2026-05',
                  '2026-04',
                  '2026-03',
                ])
                  {'count': 1, 'etag': 'etag-$key', 'key': key},
              ],
            }),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        if (request.url.path.startsWith('/api/photos/v1/timeline/buckets/')) {
          final key = request.url.pathSegments.last;
          monthReads.update(key, (count) => count + 1, ifAbsent: () => 1);
          return http.Response(
            jsonEncode({
              'items': key == '2026-03'
                  ? [
                      {
                        'archived': false,
                        'favourite': false,
                        'has_motion': false,
                        'id': marchAsset,
                        'kind': 'photo',
                        'taken_local': '2026-03-05T23:30:00',
                        'thumb_v': 'v1',
                      },
                    ]
                  : <Object>[],
            }),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        if (request.url.path.endsWith('/thumbnail/thumb')) {
          return http.Response(
            jsonEncode({
              'type': 'urn:stube:problem:unavailable',
              'title': 'Try again',
              'status': 503,
            }),
            503,
            headers: {'content-type': 'application/problem+json'},
          );
        }
        return http.Response('{}', 404);
      });
      await _start(tester, fixture, client);

      await settle(
        tester,
        done: () => tester
            .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
            .any((tile) => tile.item.id == marchAsset),
      );
      expect(
        tester
            .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
            .map((tile) => tile.item.id),
        contains(marchAsset),
      );
      expect(monthReads.values, everyElement(1), reason: '$monthReads');
      expect(indexReads, 1, reason: 'an empty month is not a reason to reread');
      client.close();
    },
  );

  testWidgets(
    'accepted_library_refreshes_invalidate_held_401_before_token_replay',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      for (final trigger in ['pull', 'resume', 'return', 'albums']) {
        await tester.pumpWidget(const SizedBox());
        final heldIndex = Completer<http.Response>();
        final indexStarted = Completer<void>();
        var indexReads = 0;
        var tokenRefreshes = 0;
        var pullRefreshCompleted = false;
        final events = <String>[];
        final client = MockClient((request) async {
          if (request.url.path == '/oauth/token') {
            tokenRefreshes++;
            events.add('token');
            return http.Response(
              jsonEncode({'error': 'invalid_grant'}),
              400,
              headers: {'content-type': 'application/json'},
            );
          }
          if (request.url.path == '/api/photos/v1/timeline/buckets') {
            indexReads++;
            events.add('index:$indexReads');
            if (indexReads == 1) {
              indexStarted.complete();
              return heldIndex.future;
            }
            return http.Response(
              jsonEncode({'buckets': <Object>[]}),
              200,
              headers: {'content-type': 'application/json'},
            );
          }
          return http.Response('{}', 404);
        });
        // The account's AuthHandler uses the same fake transport as Library reads.
        final tokenFixture = await _phone(tester, tokenClient: client);
        await _start(tester, tokenFixture, client);
        await tester.runAsync(
          () => indexStarted.future.timeout(const Duration(seconds: 2)),
        );

        events.add('callback');
        switch (trigger) {
          case 'pull':
            // Invoke the callback a pull gesture ends in. It runs synchronously
            // up to its first await, so its entry is observable without the
            // indicator's snap animation or scroll geometry.
            unawaited(
              tester
                  .widget<RefreshIndicator>(find.byType(RefreshIndicator))
                  .onRefresh()
                  .then((_) => pullRefreshCompleted = true),
            );
            break;
          case 'resume':
            tester.binding.handleAppLifecycleStateChanged(
              AppLifecycleState.resumed,
            );
            await tester.pump(const Duration(milliseconds: 100));
            break;
          case 'return':
            final scaffold = tester.widget<StubeScaffold>(
              find.byType(StubeScaffold),
            );
            scaffold.onSelected(1);
            scaffold.onSelected(0);
            break;
          case 'albums':
            tester
                .widget<StubeScaffold>(find.byType(StubeScaffold))
                .onSelected(1);
            break;
        }
        // The current read is serialized; each trigger must enter the refresh
        // path now, then its replacement read starts when this body settles.
        expect(
          indexReads,
          trigger == 'resume' ? 2 : 1,
          reason:
              '$trigger should not start a replacement before the held read settles',
        );
        if (trigger == 'pull') expect(pullRefreshCompleted, isFalse);

        events.add('release');
        heldIndex.complete(
          http.Response(
            jsonEncode({
              'type': 'urn:stube:problem:unauthenticated',
              'title': 'Sign in required',
              'status': 401,
            }),
            401,
            headers: {'content-type': 'application/problem+json'},
          ),
        );
        if (trigger == 'albums') {
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 50)),
          );
          await tester.pump();
        } else {
          await settle(tester, done: () => indexReads == 2);
        }
        expect(
          tokenRefreshes,
          0,
          reason: '$trigger made the old request stale',
        );
        expect(
          indexReads,
          trigger == 'albums' ? 1 : 2,
          reason: '$trigger should start exactly one replacement read',
        );
        expect(events, switch (trigger) {
          'resume' => ['index:1', 'callback', 'index:2', 'release'],
          'albums' => ['index:1', 'callback', 'release'],
          _ => ['index:1', 'callback', 'release', 'index:2'],
        }, reason: '$trigger entered its callback before the 401 was released');
        if (trigger == 'return') {
          expect(find.text('No photos yet'), findsOneWidget);
          await tester.pumpAndSettle();
          expect(
            indexReads,
            2,
            reason: 'return must not trigger a late duplicate',
          );
        }
        expect(find.byTooltip('Account'), findsOneWidget);
        client.close();
      }
    },
  );

  testWidgets('signed_in_library_genuine_empty_index_shows_empty_state', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    _size(tester);
    final fixture = await _phone(tester);
    var indexReads = 0;
    final client = MockClient((request) async {
      if (request.url.path == '/api/photos/v1/timeline/buckets') {
        indexReads++;
        return http.Response(
          jsonEncode({'buckets': <Object>[]}),
          200,
          headers: {'content-type': 'application/json'},
        );
      }
      return http.Response('{}', 404);
    });
    late _Sessions appSessions;
    await _start(
      tester,
      fixture,
      client,
      onSessions: (sessions) => appSessions = sessions,
    );
    await settle(
      tester,
      done: () => find.text('No photos yet').evaluate().isNotEmpty,
    );

    expect(find.text('No photos yet'), findsOneWidget);
    expect(indexReads, 1);
    expect(find.byType(PhotosLibraryScreen), findsOneWidget);
    expect(appSessions.signOutCalls, 0);
    client.close();
  });

  testWidgets('signed_in_library_401_does_not_sign_out_owner_albums', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    _size(tester);
    final browser = FakeBrowser();
    final identity = FakeServer(
      JsonWebKey.generate('RS256', keyBitLength: 2048),
    )..browser = browser;
    final client = MockClient((request) async {
      if (request.url.path == '/api/photos/v1/albums') {
        return http.Response(
          jsonEncode({'items': <Object>[], 'next_cursor': null}),
          200,
          headers: {'content-type': 'application/json'},
        );
      }
      if (request.url.path == '/api/photos/v1/timeline/buckets') {
        return _unauthorized();
      }
      if (request.url.path == '/oauth/token' &&
          request.bodyFields['grant_type'] == 'refresh_token') {
        return http.Response(
          jsonEncode({
            'access_token': 'refreshed-access',
            'refresh_token': 'rotated-refresh',
            'expires_in': 3600,
          }),
          200,
          headers: {'content-type': 'application/json'},
        );
      }
      return _forward(identity, request);
    });
    final fixture = await _phone(tester, tokenClient: client);
    late _Sessions appSessions;
    await _start(
      tester,
      fixture,
      client,
      browser: browser,
      onSessions: (sessions) => appSessions = sessions,
    );
    await settle(
      tester,
      done: () => find
          .text('Sign in again to view your library.')
          .evaluate()
          .isNotEmpty,
    );

    expect(find.byType(PhotosLibraryNavigation), findsOneWidget);
    expect(find.text('Sign in again to view your library.'), findsOneWidget);
    expect(
      tester
          .widget<PhotosLibraryScreen>(find.byType(PhotosLibraryScreen))
          .onReauthenticate,
      isNotNull,
    );
    expect(appSessions.signOutCalls, 0);
    await _selectDestination(tester, 'Albums');
    await tester.pumpAndSettle();

    expect(find.text('No albums yet'), findsOneWidget);
    expect(appSessions.signOutCalls, 0);
    client.close();
  });

  testWidgets(
    'library_401_reauthentication_cancel_failure_and_matching_success_keep_account',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final browser = FakeBrowser();
      final identity = FakeServer(
        JsonWebKey.generate('RS256', keyBitLength: 2048),
      )..browser = browser;
      late _Sessions appSessions;
      final client = MockClient((request) async {
        if (request.url.path == '/oauth/token' &&
            request.bodyFields['grant_type'] == 'refresh_token') {
          return http.Response(
            jsonEncode({'error': 'invalid_grant'}),
            400,
            headers: {'content-type': 'application/json'},
          );
        }
        if (request.url.path.startsWith('/.well-known/') ||
            request.url.path == '/oauth/token') {
          return _forward(identity, request);
        }
        if (request.url.path == '/api/photos/v1/timeline/buckets') {
          return http.Response(
            jsonEncode({
              'type': 'urn:stube:problem:unauthenticated',
              'title': 'Sign in required',
              'status': 401,
            }),
            401,
            headers: {'content-type': 'application/problem+json'},
          );
        }
        if (request.url.path == '/api/photos/v1/albums') {
          return http.Response(
            jsonEncode({'items': <Object>[], 'next_cursor': null}),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        return http.Response('{}', 404);
      });
      final fixture = await _phone(tester, tokenClient: client);
      await _start(
        tester,
        fixture,
        client,
        browser: browser,
        onSessions: (sessions) => appSessions = sessions,
      );
      await settle(
        tester,
        done: () => find.text('Sign in again').evaluate().isNotEmpty,
      );
      expect(find.text('Sign in again'), findsOneWidget);
      final before = fixture.phone.accountsSelectionFile.readAsStringSync();
      final originalSession = tester
          .widget<SignedInScreen>(find.byType(SignedInScreen))
          .session;

      await tester.tap(find.text('Sign in again'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Cancel sign-in'));
      await tester.pumpAndSettle();
      expect(find.byTooltip('Account'), findsOneWidget);
      expect(fixture.phone.accountsSelectionFile.readAsStringSync(), before);

      browser.answer = FakeBrowser.refused('access_denied');
      await tester.tap(find.text('Sign in again'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
      await settle(
        tester,
        done: () => find
            .text(
              "The server didn't let you in. Try again, or ask whoever runs it.",
            )
            .evaluate()
            .isNotEmpty,
      );
      expect(find.byTooltip('Account'), findsOneWidget);
      expect(fixture.phone.accountsSelectionFile.readAsStringSync(), before);
      await tester.tap(find.byTooltip('Cancel sign-in'));
      await tester.pumpAndSettle();

      await _selectDestination(tester, 'Albums');
      expect(find.bySemanticsLabel('Albums\nTab 2 of 2'), findsOneWidget);
      expect(appSessions.signOutCalls, 0);
      await tester.tap(find.bySemanticsLabel(RegExp(r'^Library\nTab ')));
      await tester.pump();

      await settle(
        tester,
        done: () => find.text('Sign in again').evaluate().isNotEmpty,
      );
      browser.answer = FakeBrowser.approveOwn;
      await tester.tap(find.text('Sign in again'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
      await settle(
        tester,
        done: () =>
            browser.opened.length == 2 &&
            !identical(
              tester
                  .widget<SignedInScreen>(find.byType(SignedInScreen))
                  .session,
              originalSession,
            ),
      );
      expect(browser.opened, hasLength(2));
      expect(identity.tokenRequests, hasLength(1));
      expect(appSessions.adoptionCalls, 1);
      final replacement = tester
          .widget<SignedInScreen>(find.byType(SignedInScreen))
          .session;
      expect(replacement, isNot(same(originalSession)));
      expect(replacement.record.accountId, originalSession.record.accountId);
      expect(replacement.record.accountKey, originalSession.record.accountKey);
      expect(replacement.record.accountKey, fixture.alex.record.accountKey);
      expect(
        (jsonDecode(fixture.phone.accountsSelectionFile.readAsStringSync())
            as Map<String, Object?>)['account'],
        fixture.alex.record.accountKey,
      );
      expect(appSessions.signOutCalls, 0);
      expect(fixture.phone.accountsSelectionFile.readAsStringSync(), before);
      client.close();
    },
  );

  testWidgets(
    'library_reauthentication_after_refresh_failure_keeps_albums_available',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final browser = FakeBrowser()..answer = FakeBrowser.approveOwn;
      final identity = FakeServer(
        JsonWebKey.generate('RS256', keyBitLength: 2048),
      )..browser = browser;
      var refreshCalls = 0;
      var albumReads = 0;
      final requestLog = <String>[];
      final client = MockClient((request) async {
        requestLog.add(
          '${request.method} ${request.url.path} ${request.url.path == '/oauth/token' ? request.bodyFields['grant_type'] ?? '' : ''}',
        );
        if (request.url.path == '/oauth/token' &&
            request.bodyFields['grant_type'] == 'refresh_token') {
          refreshCalls++;
          if (refreshCalls == 1) {
            return http.Response(
              jsonEncode({
                'access_token': 'refreshed-access',
                'refresh_token': 'rotated-refresh',
                'expires_in': 3600,
              }),
              200,
              headers: {'content-type': 'application/json'},
            );
          }
          return http.Response(
            jsonEncode({'error': 'invalid_grant'}),
            400,
            headers: {'content-type': 'application/json'},
          );
        }
        if (request.url.path == '/api/photos/v1/timeline/buckets') {
          return http.Response(
            jsonEncode({
              'type': 'urn:stube:problem:unauthenticated',
              'title': 'Sign in required',
              'status': 401,
            }),
            401,
            headers: {'content-type': 'application/problem+json'},
          );
        }
        if (request.url.path == '/api/photos/v1/albums') {
          albumReads++;
          return http.Response(
            jsonEncode({
              'items': [
                {
                  'count': 2,
                  'description': '',
                  'id':
                      'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4a1',
                  'role': 'owner',
                  'shared': false,
                  'title': 'Family',
                  'updated_at': '2026-01-01T00:00:00Z',
                },
              ],
              'next_cursor': null,
            }),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        return _forward(identity, request);
      });
      final fixture = await _phone(tester, tokenClient: client);
      await tester.runAsync(
        () => fixture.alex.tokens
            .adopt(
              TokenSet(
                accessToken: 'expired-access',
                refreshToken: refreshToken,
                expiresAt: DateTime.now().subtract(const Duration(minutes: 1)),
                scopes: const ['openid'],
              ),
              const SignedInAccount(
                subject: subject,
                sessionId: 'session-1',
                name: 'Alex',
                household: 'stube:identity:household:h1',
              ),
              server: Uri.parse(home),
            )
            .timeout(const Duration(seconds: 3)),
      );
      expect(fixture.alex.tokens.accessToken, 'expired-access');
      late _Sessions appSessions;
      await _start(
        tester,
        fixture,
        client,
        browser: browser,
        onSessions: (sessions) => appSessions = sessions,
      );
      final original = tester
          .widget<SignedInScreen>(find.byType(SignedInScreen))
          .session;
      await settle(
        tester,
        done: () => find.text('Sign in again').evaluate().isNotEmpty,
      );

      expect(refreshCalls, 2);
      expect(find.text('Sign in again'), findsOneWidget);
      expect(appSessions.signOutCalls, 0);
      await tester.tap(find.text('Sign in again'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
      await settle(tester, done: () => browser.opened.length == 1);
      expect(browser.opened, hasLength(1));
      await settle(tester, done: () => identity.tokenRequests.isNotEmpty);
      expect(
        identity.tokenRequests,
        hasLength(1),
        reason: 'HTTP stages: $requestLog',
      );
      await settle(tester, done: () => appSessions.adoptionCalls == 1);
      expect(appSessions.adoptionCalls, 1);
      await settle(
        tester,
        done: () => !identical(
          tester.widget<SignedInScreen>(find.byType(SignedInScreen)).session,
          original,
        ),
      );
      final replacement = tester
          .widget<SignedInScreen>(find.byType(SignedInScreen))
          .session;
      expect(identical(replacement, original), isFalse);
      expect(replacement.record.accountId, original.record.accountId);
      await settle(tester, done: () => appSessions.adoptionReturns == 1);
      expect(appSessions.adoptionReturns, 1);
      expect(replacement.record.accountKey, original.record.accountKey);

      await _selectDestination(tester, 'Albums');
      await tester.pumpAndSettle();
      expect(albumReads, 1);
      expect(find.text('Family'), findsOneWidget);
      expect(
        tester
            .widget<SignedInScreen>(find.byType(SignedInScreen))
            .session
            .record
            .accountKey,
        original.record.accountKey,
      );
      expect(appSessions.signOutCalls, 0);
      client.close();
    },
  );

  testWidgets(
    'library_401_after_successful_refresh_prompts_and_same_account_reauth_loads_albums',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final browser = FakeBrowser()..answer = FakeBrowser.approveOwn;
      final identity = FakeServer(
        JsonWebKey.generate('RS256', keyBitLength: 2048),
      )..browser = browser;
      var refreshCalls = 0;
      final indexAuthorizations = <String?>[];
      final albumAuthorizations = <String?>[];
      final client = MockClient((request) async {
        if (request.url.path == '/oauth/token' &&
            request.bodyFields['grant_type'] == 'refresh_token') {
          refreshCalls++;
          return http.Response(
            jsonEncode({
              'access_token': 'refreshed-access-$refreshCalls',
              'refresh_token': 'rotated-refresh-$refreshCalls',
              'expires_in': 3600,
            }),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        if (request.url.path == '/api/photos/v1/timeline/buckets') {
          indexAuthorizations.add(request.headers['authorization']);
          return http.Response(
            jsonEncode({
              'type': 'urn:stube:problem:unauthenticated',
              'title': 'Sign in required',
              'status': 401,
            }),
            401,
            headers: {'content-type': 'application/problem+json'},
          );
        }
        if (request.url.path == '/api/photos/v1/albums') {
          albumAuthorizations.add(request.headers['authorization']);
          return http.Response(
            jsonEncode({
              'items': [
                {
                  'count': 2,
                  'description': '',
                  'id':
                      'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4a1',
                  'role': 'owner',
                  'shared': false,
                  'title': 'Family',
                  'updated_at': '2026-01-01T00:00:00Z',
                },
              ],
              'next_cursor': null,
            }),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        return _forward(identity, request);
      });
      final fixture = await _phone(tester, tokenClient: client);
      late _Sessions appSessions;
      await _start(
        tester,
        fixture,
        client,
        browser: browser,
        onSessions: (sessions) => appSessions = sessions,
      );
      await settle(
        tester,
        done: () => find.text('Sign in again').evaluate().isNotEmpty,
      );
      final original = tester
          .widget<SignedInScreen>(find.byType(SignedInScreen))
          .session;

      expect(find.text('Sign in again'), findsOneWidget);
      expect(refreshCalls, 1, reason: 'one successful refresh, then a replay');
      expect(indexAuthorizations, [
        'Bearer $accessToken',
        'Bearer refreshed-access-1',
      ]);
      expect(appSessions.signOutCalls, 0);
      expect(
        fixture.phone.accountsFile.readAsStringSync(),
        contains(fixture.alex.record.accountId),
      );
      expect(
        fixture.phone.secrets.values[refreshTokenKey(
          fixture.alex.record.accountKey,
        )],
        'rotated-refresh-1',
      );

      await tester.tap(find.text('Sign in again'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
      await settle(tester, done: () => appSessions.adoptionReturns == 1);
      expect(identity.tokenRequests, hasLength(1));
      expect(appSessions.adoptionCalls, 1);
      final replacement = tester
          .widget<SignedInScreen>(find.byType(SignedInScreen))
          .session;
      expect(identical(replacement, original), isFalse);
      expect(replacement.record.accountId, original.record.accountId);
      expect(appSessions.signOutCalls, 0);

      await _selectDestination(tester, 'Albums');
      await tester.pumpAndSettle();
      expect(albumAuthorizations, hasLength(1));
      expect(find.text('Family'), findsOneWidget);
      client.close();
    },
  );

  testWidgets('library_reauthentication_rejects_wrong_subject_before_adopt', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    _size(tester);
    final browser = FakeBrowser()..answer = FakeBrowser.approveOwn;
    final identity = FakeServer(
      JsonWebKey.generate('RS256', keyBitLength: 2048),
      signedInSubject: 'stube:identity:account:mallory',
    )..browser = browser;
    final client = _libraryAuthClient(identity);
    final fixture = await _phone(tester, tokenClient: client);
    late _Sessions appSessions;
    await _start(
      tester,
      fixture,
      client,
      browser: browser,
      onSessions: (sessions) => appSessions = sessions,
    );
    await settle(
      tester,
      done: () => find.text('Sign in again').evaluate().isNotEmpty,
    );
    final accountsBefore = fixture.phone.accountsFile.readAsStringSync();
    final secretsBefore = Map<String, String>.of(fixture.phone.secrets.values);
    final selected = fixture.phone.accountsSelectionFile.readAsStringSync();

    await tester.tap(find.text('Sign in again'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
    await settle(
      tester,
      done: () => find
          .text("That sign-in didn't match this account. Nothing was kept.")
          .evaluate()
          .isNotEmpty,
    );

    expect(
      find.text("That sign-in didn't match this account. Nothing was kept."),
      findsOneWidget,
    );
    expect(browser.opened, hasLength(1));
    expect(identity.tokenRequests, hasLength(1));
    expect(appSessions.adoptionCalls, 0);
    expect(fixture.phone.accountsFile.readAsStringSync(), accountsBefore);
    expect(fixture.phone.secrets.values, secretsBefore);
    expect(fixture.phone.accountsSelectionFile.readAsStringSync(), selected);
    expect(
      tester
          .widget<SignedInScreen>(find.byType(SignedInScreen))
          .session
          .record
          .accountKey,
      fixture.alex.record.accountKey,
    );
    client.close();
  });

  testWidgets('library_adoption_dismissal_abandons_close_and_back', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    _size(tester);
    for (final dismissal in ['close', 'back']) {
      await tester.pumpWidget(const SizedBox.shrink());
      final browser = FakeBrowser()..answer = FakeBrowser.approveOwn;
      final identity = FakeServer(
        JsonWebKey.generate('RS256', keyBitLength: 2048),
      )..browser = browser;
      final client = _libraryAuthClient(identity);
      final fixture = await _phone(tester, tokenClient: client);
      late _Sessions appSessions;
      final adoptionGate = Completer<void>();
      await _start(
        tester,
        fixture,
        client,
        browser: browser,
        onSessions: (sessions) {
          appSessions = sessions;
          sessions.adoptionGate = adoptionGate;
        },
      );
      await settle(
        tester,
        done: () => find.text('Sign in again').evaluate().isNotEmpty,
      );
      final recordsBefore = fixture.phone.accountsFile.readAsStringSync();
      final secretsBefore = Map<String, String>.of(
        fixture.phone.secrets.values,
      );
      final original = tester
          .widget<SignedInScreen>(find.byType(SignedInScreen))
          .session;

      await tester.tap(find.text('Sign in again'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
      await settle(tester, done: () => appSessions.adoptionCalls == 1);
      expect(appSessions.adoptionCalls, 1, reason: '$dismissal: held adoption');

      switch (dismissal) {
        case 'close':
          await tester.tap(find.byTooltip('Cancel sign-in'));
          break;
        case 'back':
          await tester.binding.handlePopRoute();
          break;
      }
      await tester.pumpAndSettle();
      adoptionGate.complete();
      await settle(tester, done: () => appSessions.adoptionReturns == 1);
      expect(appSessions.adoptionReturns, 1, reason: '$dismissal: settled');

      expect(find.byTooltip('Cancel sign-in'), findsNothing);
      expect(fixture.phone.accountsFile.readAsStringSync(), recordsBefore);
      expect(fixture.phone.secrets.values, secretsBefore);
      expect(
        tester.widget<SignedInScreen>(find.byType(SignedInScreen)).session,
        same(original),
      );
      client.close();
    }
  });

  testWidgets(
    'library_adoption_finishes_session_install_after_commit_is_accepted',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      for (final dismissal in ['close', 'back']) {
        await tester.pumpWidget(const SizedBox.shrink());
        final browser = FakeBrowser()..answer = FakeBrowser.approveOwn;
        final identity = FakeServer(
          JsonWebKey.generate('RS256', keyBitLength: 2048),
        )..browser = browser;
        var libraryReads = 0;
        final requestLog = <String>[];
        final client = MockClient((request) async {
          requestLog.add(
            '${request.method} ${request.url.path} ${request.url.path == '/oauth/token' ? request.bodyFields['grant_type'] ?? '' : ''}',
          );
          if (request.url.path == '/oauth/token' &&
              request.bodyFields['grant_type'] == 'refresh_token') {
            return http.Response(
              jsonEncode({'error': 'invalid_grant'}),
              400,
              headers: {'content-type': 'application/json'},
            );
          }
          if (request.url.path == '/api/photos/v1/timeline/buckets') {
            libraryReads++;
            if (libraryReads == 1) {
              return http.Response(
                jsonEncode({
                  'type': 'urn:stube:problem:unauthenticated',
                  'title': 'Sign in required',
                  'status': 401,
                }),
                401,
                headers: {'content-type': 'application/problem+json'},
              );
            }
            return http.Response(
              jsonEncode({'buckets': <Object>[]}),
              200,
              headers: {'content-type': 'application/json'},
            );
          }
          return _forward(identity, request);
        });
        final fixture = await _phone(tester, tokenClient: client);
        late _Sessions appSessions;
        final accepted = Completer<void>();
        final cleanup = Completer<void>();
        await _start(
          tester,
          fixture,
          client,
          browser: browser,
          onSessions: (sessions) {
            appSessions = sessions;
            sessions.commitAccepted = accepted;
            sessions.commitAcceptedGate = cleanup;
          },
        );
        await settle(
          tester,
          done: () => find.text('Sign in again').evaluate().isNotEmpty,
        );
        final original = tester
            .widget<SignedInScreen>(find.byType(SignedInScreen))
            .session;
        fixture.phone.secrets.values[refreshTokenKey(
              original.record.accountKey,
            )] =
            'prior-refresh-token';

        await tester.tap(find.text('Sign in again'));
        await tester.pumpAndSettle();
        await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
        await settle(tester, done: () => accepted.isCompleted);
        expect(
          accepted.isCompleted,
          isTrue,
          reason:
              'post-write commit boundary was not reached: browser=${browser.opened.length}, tokenRequests=${identity.tokenRequests.length}, adoptions=${appSessions.adoptionCalls}/${appSessions.adoptionReturns}, requests=$requestLog',
        );
        expect(appSessions.adoptionCalls, 1);

        expect(
          fixture.phone.secrets.values[refreshTokenKey(
            original.record.accountKey,
          )],
          refreshToken,
          reason: 'the accepted account commit stores its refresh token',
        );
        expect(
          fixture.phone.accountsFile.readAsStringSync(),
          contains(original.record.accountId),
        );
        expect(
          tester.widget<SignedInScreen>(find.byType(SignedInScreen)).session,
          same(original),
        );
        switch (dismissal) {
          case 'close':
            await tester.tap(find.byTooltip('Cancel sign-in'));
            break;
          case 'back':
            await tester.binding.handlePopRoute();
            break;
        }
        await tester.pumpAndSettle();
        expect(find.byTooltip('Cancel sign-in'), findsNothing);

        cleanup.complete();
        await settle(
          tester,
          done: () => !identical(
            tester.widget<SignedInScreen>(find.byType(SignedInScreen)).session,
            original,
          ),
        );
        expect(libraryReads, 2);
        expect(find.text('No photos yet'), findsOneWidget);
        final replacement = tester
            .widget<SignedInScreen>(find.byType(SignedInScreen))
            .session;
        expect(replacement, isNot(same(original)));
        expect(replacement.record.accountKey, original.record.accountKey);
        client.close();
      }
    },
  );

  testWidgets(
    'library_reauth_keeps_a_queued_albums_401_from_signing_out_the_replaced_session',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final browser = FakeBrowser()..answer = FakeBrowser.approveOwn;
      final identity = FakeServer(
        JsonWebKey.generate('RS256', keyBitLength: 2048),
      )..browser = browser;
      var albumReads = 0;
      var reauthed = false;
      var refreshCalls = 0;
      final client = MockClient((request) async {
        if (request.url.path == '/oauth/token' &&
            request.bodyFields['grant_type'] == 'refresh_token') {
          refreshCalls++;
          if (refreshCalls > 1) {
            return http.Response(
              jsonEncode({'error': 'invalid_grant'}),
              400,
              headers: {'content-type': 'application/json'},
            );
          }
          return http.Response(
            jsonEncode({
              'access_token': 'refreshed-access-$refreshCalls',
              'refresh_token': 'rotated-refresh-$refreshCalls',
              'expires_in': 3600,
            }),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        if (request.url.path == '/api/photos/v1/timeline/buckets') {
          return reauthed
              ? http.Response(
                  jsonEncode({'buckets': <Object>[]}),
                  200,
                  headers: {'content-type': 'application/json'},
                )
              : _unauthorized();
        }
        if (request.url.path == '/api/photos/v1/albums') {
          albumReads++;
          return reauthed ? _albumsPage() : _unauthorized();
        }
        if (request.url.path == '/oauth/token') reauthed = true;
        return _forward(identity, request);
      });
      final fixture = await _phone(tester, tokenClient: client);
      late _Sessions appSessions;
      final accepted = Completer<void>();
      final cleanup = Completer<void>();
      await _start(
        tester,
        fixture,
        client,
        browser: browser,
        onSessions: (sessions) {
          appSessions = sessions;
          sessions.commitAccepted = accepted;
          sessions.commitAcceptedGate = cleanup;
        },
      );
      await settle(
        tester,
        done: () => find.text('Sign in again').evaluate().isNotEmpty,
      );
      final original = tester
          .widget<SignedInScreen>(find.byType(SignedInScreen))
          .session;
      await tester.tap(find.text('Sign in again'));
      await tester.pumpAndSettle();
      // The old sign-in has really ended: its next refresh answers `invalid_grant`.
      await tester.runAsync(original.tokens.refresh);
      expect(original.tokens.serverConfirmedRevocation, isTrue);
      await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
      await settle(tester, done: () => accepted.isCompleted);
      expect(accepted.isCompleted, isTrue);

      final albumsAuthenticationFailure = tester
          .widget<SignedInScreen>(find.byType(SignedInScreen))
          .onAuthenticationFailure!;
      unawaited(albumsAuthenticationFailure(original));
      await tester.pump(const Duration(milliseconds: 50));
      await tester.pump();
      expect(appSessions.signOutCalls, 0);
      cleanup.complete();
      await settle(
        tester,
        done: () =>
            appSessions.signOutCalls > 0 ||
            (find.byType(SignedInScreen).evaluate().isNotEmpty &&
                !identical(
                  tester
                      .widget<SignedInScreen>(find.byType(SignedInScreen))
                      .session,
                  original,
                )),
      );
      expect(appSessions.signOutCalls, 0);
      final replacement = tester
          .widget<SignedInScreen>(find.byType(SignedInScreen))
          .session;
      expect(replacement, isNot(same(original)));
      expect(replacement.record.accountId, original.record.accountId);
      expect(appSessions.signOutCalls, 0);
      expect(find.textContaining('Signed out'), findsNothing);
      await _selectDestination(tester, 'Albums');
      await tester.pumpAndSettle();
      expect(albumReads, 1);
      expect(find.text('Family'), findsOneWidget);
      client.close();
    },
  );

  testWidgets(
    'library_reauth_cancel_lets_a_queued_albums_401_sign_out_the_account',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final browser = FakeBrowser()..answer = FakeBrowser.approveOwn;
      final identity = FakeServer(
        JsonWebKey.generate('RS256', keyBitLength: 2048),
      )..browser = browser;
      var reauthed = false;
      var refreshCalls = 0;
      final client = MockClient((request) async {
        if (request.url.path == '/oauth/token' &&
            request.bodyFields['grant_type'] == 'refresh_token') {
          refreshCalls++;
          if (refreshCalls > 1) {
            return http.Response(
              jsonEncode({'error': 'invalid_grant'}),
              400,
              headers: {'content-type': 'application/json'},
            );
          }
          return http.Response(
            jsonEncode({
              'access_token': 'refreshed-access-$refreshCalls',
              'refresh_token': 'rotated-refresh-$refreshCalls',
              'expires_in': 3600,
            }),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        if (request.url.path == '/api/photos/v1/timeline/buckets') {
          return reauthed
              ? http.Response(
                  jsonEncode({'buckets': <Object>[]}),
                  200,
                  headers: {'content-type': 'application/json'},
                )
              : _unauthorized();
        }
        if (request.url.path == '/api/photos/v1/albums') {
          return reauthed ? _albumsPage() : _unauthorized();
        }
        if (request.url.path == '/oauth/token') reauthed = true;
        return _forward(identity, request);
      });
      final fixture = await _phone(tester, tokenClient: client);
      late _Sessions appSessions;
      final accepted = Completer<void>();
      final cleanup = Completer<void>();
      await _start(
        tester,
        fixture,
        client,
        browser: browser,
        onSessions: (sessions) {
          appSessions = sessions;
          sessions.commitAccepted = accepted;
          sessions.commitAcceptedGate = cleanup;
        },
      );
      await settle(
        tester,
        done: () => find.text('Sign in again').evaluate().isNotEmpty,
      );
      final original = tester
          .widget<SignedInScreen>(find.byType(SignedInScreen))
          .session;
      await tester.tap(find.text('Sign in again'));
      await tester.pumpAndSettle();
      // The old sign-in has really ended: its next refresh answers `invalid_grant`.
      await tester.runAsync(original.tokens.refresh);
      expect(original.tokens.serverConfirmedRevocation, isTrue);
      final albumsAuthenticationFailure = tester
          .widget<SignedInScreen>(find.byType(SignedInScreen))
          .onAuthenticationFailure!;
      unawaited(albumsAuthenticationFailure(original));
      await tester.pump(const Duration(milliseconds: 50));
      expect(appSessions.signOutCalls, 0);
      expect(find.byTooltip('Cancel sign-in'), findsOneWidget);

      await tester.tap(find.byTooltip('Cancel sign-in'));
      await settle(tester, done: () => appSessions.signOutCalls == 1);
      expect(appSessions.signOutCalls, 1);
      await tester.pumpAndSettle();
      expect(find.byTooltip('Cancel sign-in'), findsNothing);
      client.close();
    },
  );

  testWidgets(
    'delayed_library_oauth_after_account_replacement_is_not_adopted',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final browser = FakeBrowser()..answer = FakeBrowser.approveOwn;
      final browserGate = Completer<void>();
      browser.gate = browserGate;
      final identity = FakeServer(
        JsonWebKey.generate('RS256', keyBitLength: 2048),
      )..browser = browser;
      final inner = _libraryAuthClient(identity);
      final events = <String>[];
      final client = MockClient((request) async {
        if (request.url.path == '/oauth/token' &&
            request.bodyFields['grant_type'] == 'authorization_code') {
          events.add('token');
        }
        return http.Response.fromStream(await inner.send(_copy(request)));
      });
      final fixture = await _phone(tester, tokenClient: client);
      late _Sessions appSessions;
      await _start(
        tester,
        fixture,
        client,
        browser: browser,
        onSessions: (sessions) => appSessions = sessions,
        selectionLog: (code) => events.add('log:$code'),
      );
      await settle(
        tester,
        done: () => find.text('Sign in again').evaluate().isNotEmpty,
      );
      final recordsBefore = fixture.phone.accountsFile.readAsStringSync();
      final secretsBefore = Map<String, String>.of(
        fixture.phone.secrets.values,
      );

      await tester.tap(find.text('Sign in again'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
      await settle(tester, done: () => browser.opened.isNotEmpty);
      await tester.tap(find.byTooltip('Cancel sign-in'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(
          ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
        ),
      );
      await settle(
        tester,
        done: () =>
            tester
                .widget<SignedInScreen>(find.byType(SignedInScreen))
                .session
                .record
                .accountKey ==
            fixture.bea.record.accountKey,
      );

      expect(browser.opened, hasLength(1));
      expect(browser.answered, 0);
      final tokenRequestsBefore = identity.tokenRequests.length;
      final marker = events.length;
      events.add('release');
      browserGate.complete();
      await tester.runAsync(() async {
        for (var i = 0; i < 100; i++) {
          if (events.contains('log:sign_in_abandoned')) return;
          await Future<void>.delayed(const Duration(milliseconds: 50));
        }
      });
      await tester.pump();
      expect(
        events.sublist(marker),
        ['release', 'token', 'log:sign_in_abandoned'],
        reason:
            'the released attempt exchanged its code, then found itself stale',
      );
      expect(identity.tokenRequests.length, tokenRequestsBefore + 1);
      expect(browser.answered, 1);
      expect(appSessions.adoptionCalls, 0);
      expect(appSessions.signOutCalls, 0);
      expect(fixture.phone.accountsFile.readAsStringSync(), recordsBefore);
      expect(fixture.phone.secrets.values, secretsBefore);
      expect(
        tester
            .widget<SignedInScreen>(find.byType(SignedInScreen))
            .session
            .record
            .accountKey,
        fixture.bea.record.accountKey,
      );
      client.close();
      inner.close();
    },
  );

  testWidgets(
    'stale_library_reauthentication_action_is_rejected_after_switch',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final browser = FakeBrowser();
      final fixture = await _phone(tester);
      final client = MockClient((request) async {
        if (request.url.path == '/api/photos/v1/timeline/buckets') {
          return http.Response(
            jsonEncode({
              'type': 'urn:stube:problem:unauthenticated',
              'title': 'Sign in required',
              'status': 401,
            }),
            401,
            headers: {'content-type': 'application/problem+json'},
          );
        }
        return http.Response('{}', 404);
      });
      await _start(tester, fixture, client, browser: browser);
      await settle(
        tester,
        done: () => find.text('Sign in again').evaluate().isNotEmpty,
      );
      final staleAction = tester
          .widget<PhotosLibraryScreen>(find.byType(PhotosLibraryScreen))
          .onReauthenticate!;

      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(
          ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
        ),
      );
      await settle(
        tester,
        done: () =>
            tester
                .widget<SignedInScreen>(find.byType(SignedInScreen))
                .session
                .record
                .accountKey ==
            fixture.bea.record.accountKey,
      );

      staleAction();
      await tester.pump();
      expect(browser.opened, isEmpty);
      expect(find.byTooltip('Cancel sign-in'), findsNothing);
      expect(find.byTooltip('Account'), findsOneWidget);
      expect(
        tester
            .widget<SignedInScreen>(find.byType(SignedInScreen))
            .session
            .record
            .accountKey,
        fixture.bea.record.accountKey,
      );
      client.close();
    },
  );

  testWidgets(
    'signed_in_library_discards_held_old_account_index_after_switch',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final fixture = await _phone(tester);
      final heldAlexIndex = Completer<http.Response>();
      final alexIndexStarted = Completer<void>();
      var alexMonthReads = 0;
      var beaIndexReads = 0;
      final client = MockClient((request) async {
        if (request.url.path == '/api/photos/v1/timeline/buckets' &&
            request.url.host == fixture.alex.server.origin.host) {
          alexIndexStarted.complete();
          return heldAlexIndex.future;
        }
        if (request.url.path == '/api/photos/v1/timeline/buckets' &&
            request.url.host == fixture.bea.server.origin.host) {
          beaIndexReads++;
          return http.Response(
            jsonEncode({'buckets': <Object>[]}),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        if (request.url.path.startsWith('/api/photos/v1/timeline/buckets/') &&
            request.url.host == fixture.alex.server.origin.host) {
          alexMonthReads++;
          return http.Response(
            jsonEncode({
              'items': [
                {
                  'archived': false,
                  'favourite': false,
                  'has_motion': false,
                  'id':
                      'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-000000000001',
                  'kind': 'photo',
                  'taken_local': '2026-07-05T23:30:00',
                  'thumb_v': 'v1',
                },
              ],
            }),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        return http.Response('{}', 404);
      });
      await _start(tester, fixture, client);
      await tester.runAsync(
        () => alexIndexStarted.future.timeout(const Duration(seconds: 2)),
      );

      await tester.tap(find.byTooltip('Account'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      await tester.tap(
        find.byKey(
          ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
        ),
      );
      await settle(
        tester,
        done: () =>
            beaIndexReads == 1 &&
            find.text('No photos yet').evaluate().isNotEmpty,
      );
      expect(find.text('B'), findsOneWidget);

      heldAlexIndex.complete(
        http.Response(
          jsonEncode({
            'buckets': [
              {'count': 1, 'etag': 'old', 'key': '2026-07'},
            ],
          }),
          200,
          headers: {'content-type': 'application/json'},
        ),
      );
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 50)),
      );
      await tester.pumpAndSettle();

      expect(find.text('No photos yet'), findsOneWidget);
      expect(find.byType(StubeMediaTile), findsNothing);
      expect(alexMonthReads, 0);
      expect(beaIndexReads, 1);
      expect(find.textContaining('Signed out'), findsNothing);
      client.close();
    },
  );

  testWidgets(
    'signed_in_library_keyed_account_switch_disposes_loaded_library',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final fixture = await _phone(tester);
      const prefix = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-';
      const alexAsset = '${prefix}000000000001';
      const alexLate = '${prefix}000000000002';
      const beaAsset = '${prefix}000000000003';
      final alexHost = fixture.alex.server.origin.host;
      final beaHost = fixture.bea.server.origin.host;
      final requests = <http.Request>[];
      final beaIndex = Completer<http.Response>();
      final lateThumbnail = Completer<http.Response>();
      http.Response png() => http.Response.bytes(
        base64Decode(_pixelPng),
        200,
        headers: {'content-type': 'image/png'},
      );
      final client = MockClient((request) async {
        _record(requests, request);
        final path = request.url.path;
        final alex = request.url.host == alexHost;
        if (path == '/api/photos/v1/timeline/buckets') {
          return alex
              ? _okJson({
                  'buckets': [
                    {'count': 2, 'etag': 'july', 'key': '2026-07'},
                  ],
                })
              : beaIndex.future;
        }
        if (path.startsWith('/api/photos/v1/timeline/buckets/')) {
          return _okJson({
            'items': [
              for (final id in alex ? [alexAsset, alexLate] : [beaAsset])
                _timelineItem(id),
            ],
          });
        }
        if (path.contains('/thumbnail/')) {
          return alex && path.contains(alexLate.split(':').last)
              ? lateThumbnail.future
              : png();
        }
        return http.Response('{}', 404);
      });
      await _start(tester, fixture, client);

      MemoryImage? provider(String id) =>
          tester
                  .widgetList<StubeMediaTile>(
                    find.byType(StubeMediaTile, skipOffstage: false),
                  )
                  .where((tile) => tile.item.id == id)
                  .firstOrNull
                  ?.item
                  .thumb
              as MemoryImage?;
      bool decoded(MemoryImage? image) =>
          image != null &&
          PaintingBinding.instance.imageCache.statusForKey(image).tracked;
      await settle(tester, done: () => decoded(provider(alexAsset)));
      final alexImage = provider(alexAsset)!;
      expect(_libraryTileIds(tester), {alexAsset, alexLate});
      expect(decoded(alexImage), isTrue);
      final oldLibrary = tester.state(find.byType(PhotosLibraryScreen));
      expect(_thumbnailRequests(requests, alexLate), hasLength(1));
      expect(lateThumbnail.isCompleted, isFalse);

      await tester.tap(find.byTooltip('Account'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      await tester.tap(
        find.byKey(
          ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
        ),
      );
      for (var i = 0; i < 80 && oldLibrary.mounted; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 25)),
        );
        await tester.pump();
      }
      final alexRequests = requests
          .where((request) => request.url.host == alexHost)
          .length;

      expect(oldLibrary.mounted, isFalse);
      expect(find.byType(StubeMediaTile, skipOffstage: false), findsNothing);
      expect(decoded(alexImage), isFalse);
      expect(find.text('Loading your library'), findsOneWidget);

      lateThumbnail.complete(png());
      await elapse(tester);
      expect(find.byType(StubeMediaTile, skipOffstage: false), findsNothing);
      expect(
        requests.where((request) => request.url.host == alexHost),
        hasLength(alexRequests),
      );

      final beforeBea = requests.length;
      beaIndex.complete(
        _okJson({
          'buckets': [
            {'count': 1, 'etag': 'july', 'key': '2026-07'},
          ],
        }),
      );
      await settle(tester, done: () => decoded(provider(beaAsset)));
      expect(_libraryTileIds(tester), {beaAsset});
      expect(
        requests.skip(beforeBea).every((r) => r.url.host == beaHost),
        isTrue,
      );
      _expectDiscoveryOrigins({home, _secondServer});
      client.close();
    },
  );

  testWidgets(
    'signed_in_navigation_retains_album_cursor_contents_and_scroll_offset',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final semantics = tester.ensureSemantics();
      final fixture = await _phone(tester);
      final requests = <http.Request>[];
      final client = MockClient((request) async {
        // The app asks once for the account's language, whatever tab shows.
        if (request.url.path == '/api/v1/me/session') {
          return http.Response('', 404);
        }
        _record(requests, request);
        if (request.url.path == '/api/photos/v1/albums') {
          final cursor = request.url.queryParameters['cursor'];
          return http.Response(
            jsonEncode({
              'items': cursor == null
                  ? [
                      for (var index = 0; index < 20; index++)
                        {
                          'count': 2,
                          'description': '',
                          'id':
                              '00000000-0000-7000-8000-${(index + 1).toRadixString(16).padLeft(12, '0')}',
                          'role': 'owner',
                          'shared': false,
                          'title': 'Home album $index',
                          'updated_at': '2026-01-01T00:00:00Z',
                        },
                    ]
                  : cursor == 'albums-page-2'
                  ? [
                      {
                        'count': 2,
                        'description': '',
                        'id': '00000000-0000-7000-8000-000000000021',
                        'role': 'owner',
                        'shared': false,
                        'title': 'Home album 20',
                        'updated_at': '2026-01-01T00:00:00Z',
                      },
                    ]
                  : [
                      {
                        'count': 2,
                        'description': '',
                        'id': '00000000-0000-7000-8000-000000000022',
                        'role': 'owner',
                        'shared': false,
                        'title': 'Home album 21',
                        'updated_at': '2026-01-01T00:00:00Z',
                      },
                    ],
              'next_cursor': cursor == null
                  ? 'albums-page-2'
                  : cursor == 'albums-page-2'
                  ? 'albums-page-3'
                  : null,
            }),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        if (request.url.path.endsWith('/assets')) {
          return http.Response(
            jsonEncode({'items': <Object>[], 'next_cursor': null}),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        return http.Response('', 404);
      });
      await _start(tester, fixture, client, libraryContentBuilder: _library);
      expect(find.text('Library for Alex'), findsOneWidget);

      final libraryScroll = verticalScrollable.first;
      await tester.drag(libraryScroll, const Offset(0, -900));
      await tester.pumpAndSettle();
      final libraryOffset = tester
          .state<ScrollableState>(libraryScroll)
          .position
          .pixels;
      expect(libraryOffset, greaterThan(300));

      await _selectDestination(tester, 'Albums');
      await tester.pumpAndSettle();
      expect(find.text('Home album 0'), findsOneWidget);
      final lastAlbum = find.text('Home album 19');
      expect(lastAlbum, findsOneWidget);
      expect(requests, hasLength(1));
      expect(requests.single.url.host, 'home.example.org');
      expect(requests.single.url.path, '/api/photos/v1/albums');
      expect(requests.single.url.queryParameters['filter'], 'owned');
      expect(requests.single.headers['authorization'], 'Bearer $accessToken');
      final albumScroll = _albumListScroll();
      await tester.ensureVisible(find.text('Load more albums'));
      await tester.ensureVisible(find.text('Load more albums'));
      await tester.pump();
      await tester.tap(find.text('Load more albums'));
      await tester.pumpAndSettle();
      expect(find.text('Home album 20'), findsOneWidget);
      expect(
        requests.where((request) => request.url.path.endsWith('/albums')),
        hasLength(2),
      );
      await tester.ensureVisible(lastAlbum);
      await tester.pumpAndSettle();
      final albumsOffset = tester
          .state<ScrollableState>(albumScroll)
          .position
          .pixels;
      expect(albumsOffset, greaterThan(0));
      final albumTile = find.ancestor(
        of: lastAlbum,
        matching: find.byType(InkWell),
      );
      final tile = tester.widget<InkWell>(albumTile);
      expect(tile.canRequestFocus, isTrue);
      expect(tile.onTap, isNotNull);

      await _selectDestination(tester, 'Library');
      await _selectDestination(tester, 'Albums');
      expect(find.text('Home album 20'), findsOneWidget);
      expect(
        tester.state<ScrollableState>(albumScroll).position.pixels,
        albumsOffset,
      );
      expect(
        requests.where((request) => request.url.path.endsWith('/albums')),
        hasLength(4),
        reason: 'coming back reads both loaded pages again',
      );

      final firstAlbum = find.text('Home album 0');
      await tester.ensureVisible(firstAlbum);
      await tester.tap(firstAlbum);
      await tester.pumpAndSettle();
      expect(find.text('No photos in this album'), findsOneWidget);
      expect(
        requests.where((request) => request.url.path.endsWith('/assets')),
        hasLength(1),
      );
      await _selectDestination(tester, 'Library');
      expect(
        find.text('No photos in this album', skipOffstage: false),
        findsOneWidget,
      );
      expect(
        tester
            .widget<TickerMode>(
              find.byKey(
                const ValueKey('photos-destination-ticker-1'),
                skipOffstage: false,
              ),
            )
            .enabled,
        isFalse,
      );
      expect(
        tester
            .widget<ExcludeFocus>(
              find.byKey(
                const ValueKey('photos-destination-focus-1'),
                skipOffstage: false,
              ),
            )
            .excluding,
        isTrue,
      );
      expect(
        tester
            .widget<ExcludeSemantics>(
              find.byKey(
                const ValueKey('photos-destination-semantics-1'),
                skipOffstage: false,
              ),
            )
            .excluding,
        isTrue,
      );
      expect(
        tester
            .widget<IgnorePointer>(
              find.byKey(
                const ValueKey('photos-destination-pointer-1'),
                skipOffstage: false,
              ),
            )
            .ignoring,
        isTrue,
      );
      await _selectDestination(tester, 'Albums');
      expect(find.text('No photos in this album'), findsOneWidget);
      expect(
        requests.where((request) => request.url.path.endsWith('/assets')),
        hasLength(1),
      );
      await tester.tap(find.byTooltip('Back to Albums'));
      await tester.pumpAndSettle();
      expect(find.text('Home album 20'), findsOneWidget);
      await tester.ensureVisible(find.text('Load more albums'));
      await tester.ensureVisible(find.text('Load more albums'));
      await tester.pump();
      await tester.tap(find.text('Load more albums'));
      await tester.pumpAndSettle();
      expect(find.text('Home album 21'), findsOneWidget);
      final albumRequests = requests
          .where((request) => request.url.path.endsWith('/albums'))
          .toList();
      expect(
        albumRequests,
        hasLength(7),
        reason: 'the list was read again behind the open album',
      );
      expect(
        albumRequests.map((request) => request.url.queryParameters['cursor']),
        [
          for (var read = 0; read < 3; read++) ...[null, 'albums-page-2'],
          'albums-page-3',
        ],
      );

      await _selectDestination(tester, 'Library');
      final returnedScroll = find.descendant(
        of: find.byKey(const ValueKey('photos-library-scroll')),
        matching: verticalScrollable,
      );
      expect(
        tester.state<ScrollableState>(returnedScroll).position.pixels,
        libraryOffset,
      );

      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      expect(
        find.byKey(
          ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
        ),
        findsOneWidget,
      );
      await tester.tap(find.byType(BackButton));
      await tester.pumpAndSettle();
      expect(
        tester
            .state<ScrollableState>(
              find.descendant(
                of: find.byKey(const ValueKey('photos-library-scroll')),
                matching: verticalScrollable,
              ),
            )
            .position
            .pixels,
        libraryOffset,
      );

      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(
          ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
        ),
      );
      await settle(
        tester,
        done: () => find.text('Library for Bea').evaluate().isNotEmpty,
      );
      expect(find.text('Library for Alex'), findsNothing);
      expect(find.text('Library for Bea'), findsOneWidget);
      expect(find.text('Home album 21'), findsNothing);
      expect(
        tester
            .state<ScrollableState>(
              find.descendant(
                of: find.byKey(const ValueKey('photos-library-scroll')),
                matching: verticalScrollable,
              ),
            )
            .position
            .pixels,
        0,
      );
      await _selectDestination(tester, 'Albums');
      await tester.pumpAndSettle();
      expect(
        requests.where((request) => request.url.host == 'second.example.org'),
        hasLength(1),
      );
      expect(requests.last.url.host, 'second.example.org');
      expect(requests.last.url.queryParameters['filter'], 'owned');
      semantics.dispose();
      expect(tester.takeException(), isNull);
      _expectDiscoveryOrigins({home, _secondServer});
      client.close();
    },
  );

  testWidgets('signed_in_library_account_menu_can_sign_out_last_account', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    final fixture = await _phone(tester);
    final client = MockClient((_) async => http.Response('{}', 404));
    await _start(
      tester,
      fixture,
      client,
      libraryContentBuilder: _library,
      sessions: [fixture.alex],
    );

    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(ListTile, 'Sign out'));
    await tester.pumpAndSettle();
    expect(find.text('Sign out of Stube Photos?'), findsOneWidget);
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await settle(
      tester,
      done: () =>
          find.text('Library for Alex', skipOffstage: false).evaluate().isEmpty,
    );

    expect(find.byTooltip('Account'), findsNothing);
    client.close();
  });

  testWidgets(
    'signed_in_library_sign_out_dialog_says_what_happens_to_a_share_that_is_still_being_added',
    (tester) async {
      platform(TargetPlatform.android);
      final fixture = await _phone(tester);
      final client = MockClient((_) async => http.Response('{}', 404));
      await _start(
        tester,
        fixture,
        client,
        libraryContentBuilder: _library,
        sessions: [fixture.alex],
      );

      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(ListTile, 'Sign out'));
      await tester.pumpAndSettle();

      expect(
        find.text(
          'Shared items still being added stop, and you’d need to share them '
          'again. The originals stay where they are.',
        ),
        findsOneWidget,
      );
      client.close();
    },
  );

  testWidgets('signed_in_library_announces_failed_account_switch_once', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    final semantics = tester.ensureSemantics();
    final fixture = await _phone(tester);
    final client = MockClient((_) async => http.Response('{}', 404));
    await _start(
      tester,
      fixture,
      client,
      libraryContentBuilder: _library,
      failRestoreAccount: fixture.bea.record.accountKey,
    );

    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(ValueKey<String>('photos-account:Bea on $_shownSecondServer')),
    );
    await settle(
      tester,
      done: () => find
          .text("Couldn't recheck this account. It wasn't switched.")
          .evaluate()
          .isNotEmpty,
    );
    final notice = find.text(
      "Couldn't recheck this account. It wasn't switched.",
    );
    expect(notice, findsOneWidget);
    expect(tester.getSemantics(notice).flagsCollection.isLiveRegion, isTrue);
    expect(find.text('Library for Alex'), findsOneWidget);
    expect(find.text('Library for Bea'), findsNothing);

    semantics.dispose();
    client.close();
  });

  testWidgets(
    'hidden_album_auth_expiry_dismisses_picker_and_rejects_stale_choice',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final albumResponse = Completer<http.Response>();
      final albumStarted = Completer<void>();
      final client = MockClient((request) async {
        if (request.url.path == '/api/photos/v1/albums') {
          if (!albumStarted.isCompleted) albumStarted.complete();
          return albumResponse.future;
        }
        if (request.url.path == '/oauth/token') {
          return http.Response(
            jsonEncode({'error': 'invalid_grant'}),
            400,
            headers: {'content-type': 'application/json'},
          );
        }
        return http.Response('{}', 404);
      });
      final fixture = await _phone(tester, tokenClient: client);
      late _Sessions appSessions;
      await _start(
        tester,
        fixture,
        client,
        libraryContentBuilder: _library,
        onSessions: (sessions) => appSessions = sessions,
      );

      await _selectDestination(tester, 'Albums');
      // Only what the person asks for ends the session; the list that loads by itself does not.
      await tester.tap(find.text('Shared with me'));
      await tester.pump();
      expect(albumStarted.isCompleted, isTrue);
      await _selectDestination(tester, 'Library');
      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      final choice = tester.widget<ListTile>(
        find.descendant(
          of: find.byKey(
            ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
          ),
          matching: find.byType(ListTile),
        ),
      );
      final staleChoice = choice.onTap!;

      albumResponse.complete(
        http.Response(
          jsonEncode({
            'type': 'urn:stube:problem:unauthenticated',
            'title': 'Sign in required',
            'status': 401,
          }),
          401,
          headers: {'content-type': 'application/problem+json'},
        ),
      );
      await settle(
        tester,
        done: () => find.textContaining('Signed out').evaluate().isNotEmpty,
      );

      expect(appSessions.signOutCalls, 1);
      expect(
        find.byKey(
          ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
        ),
        findsNothing,
      );
      expect(find.textContaining('Signed out'), findsOneWidget);
      staleChoice();
      await tester.pumpAndSettle();
      expect(appSessions.signOutCalls, 1);
      expect(find.textContaining('Signed out'), findsOneWidget);
      expect(find.byType(PhotosLibraryNavigation), findsNothing);
      expect(tester.takeException(), isNull);
      client.close();
    },
  );

  testWidgets(
    'hidden_album_auth_expiry_dismisses_pending_signout_confirmation',
    (tester) async {
      platform(TargetPlatform.android);
      _size(tester);
      final albumResponse = Completer<http.Response>();
      final albumStarted = Completer<void>();
      final client = MockClient((request) async {
        if (request.url.path == '/api/photos/v1/albums') {
          if (!albumStarted.isCompleted) albumStarted.complete();
          return albumResponse.future;
        }
        if (request.url.path == '/oauth/token') {
          return http.Response(
            jsonEncode({'error': 'invalid_grant'}),
            400,
            headers: {'content-type': 'application/json'},
          );
        }
        return http.Response('{}', 404);
      });
      final fixture = await _phone(tester, tokenClient: client);
      late _Sessions appSessions;
      await _start(
        tester,
        fixture,
        client,
        libraryContentBuilder: _library,
        onSessions: (sessions) => appSessions = sessions,
      );

      await _selectDestination(tester, 'Albums');
      // Only what the person asks for ends the session; the list that loads by itself does not.
      await tester.tap(find.text('Shared with me'));
      await tester.pump();
      expect(albumStarted.isCompleted, isTrue);
      await _selectDestination(tester, 'Library');
      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.descendant(
          of: find.byKey(const ValueKey<String>('photos-settings')),
          matching: find.text('Sign out'),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Sign out of Stube Photos?'), findsOneWidget);
      final staleConfirmation = tester
          .widget<FilledButton>(find.widgetWithText(FilledButton, 'Sign out'))
          .onPressed!;

      albumResponse.complete(
        http.Response(
          jsonEncode({
            'type': 'urn:stube:problem:unauthenticated',
            'title': 'Sign in required',
            'status': 401,
          }),
          401,
          headers: {'content-type': 'application/problem+json'},
        ),
      );
      await settle(
        tester,
        done: () => find.textContaining('Signed out').evaluate().isNotEmpty,
      );

      expect(appSessions.signOutCalls, 1);
      expect(find.text('Sign out of Stube Photos?'), findsNothing);
      expect(find.textContaining('Signed out'), findsOneWidget);
      staleConfirmation();
      await tester.pumpAndSettle();
      expect(appSessions.signOutCalls, 1);
      expect(find.textContaining('Signed out'), findsOneWidget);
      expect(tester.takeException(), isNull);
      client.close();
    },
  );

  testWidgets(
    'saved_signedin_launch_callbacks_are_bound_to_rendered_session_and_lifetime',
    (tester) async {
      platform(TargetPlatform.android);
      final fixture = await _phone(tester);
      final observer = _CountingNavigatorObserver();
      var activeSession = fixture.alex;
      var showScreen = true;
      var composeLibrary = true;
      var signOutCalls = 0;
      var choiceCalls = 0;
      StateSetter? setHost;
      final client = MockClient((_) async => http.Response('{}', 404));
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          navigatorObservers: [observer],
          home: StatefulBuilder(
            builder: (context, setState) {
              setHost = setState;
              if (!showScreen) return const SizedBox.shrink();
              return SignedInScreen(
                session: activeSession,
                httpClient: NoHouseholdOwner(client),
                isSessionActive: (session) => identical(session, activeSession),
                onAuthenticationFailure: (_) async {},
                onSignOut: (_) async {
                  signOutCalls++;
                },
                accountChoices: [
                  (
                    accountKey: fixture.bea.record.accountKey,
                    label: 'Bea on $_shownSecondServer',
                    name: 'Bea',
                    email: null,
                    address: _secondServer,
                    explanation: 'A separate server',
                    onSelected: () => choiceCalls++,
                  ),
                ],
                libraryContentBuilder: composeLibrary ? _library : null,
              );
            },
          ),
        ),
      );
      final stateBeforeReplacement = tester.state(find.byType(SignedInScreen));
      final staleAccountLaunch = tester
          .widget<IconButton>(find.byType(IconButton))
          .onPressed!;

      setHost!(() => activeSession = fixture.bea);
      await tester.pumpAndSettle();
      expect(
        identical(
          tester.state(find.byType(SignedInScreen)),
          stateBeforeReplacement,
        ),
        isTrue,
      );
      final routesBeforeStaleLaunch = observer.pushes;
      staleAccountLaunch();
      await tester.pumpAndSettle();
      expect(observer.pushes, routesBeforeStaleLaunch);
      expect(
        find.byKey(const ValueKey<String>('photos-settings')),
        findsNothing,
      );

      setHost!(() => composeLibrary = false);
      await tester.pumpAndSettle();
      final staleSwitchLaunch = tester
          .widget<TextButton>(find.widgetWithText(TextButton, 'Switch account'))
          .onPressed!;
      final staleInlineSignOut = tester
          .widget<TextButton>(find.widgetWithText(TextButton, 'Sign out'))
          .onPressed!;

      setHost!(() => composeLibrary = true);
      await tester.pumpAndSettle();
      await tester.tap(find.byType(IconButton));
      await tester.pumpAndSettle();
      final pickerRouteCount = observer.pushes;
      staleInlineSignOut();
      await tester.pumpAndSettle();
      expect(observer.pushes, pickerRouteCount);
      expect(find.text('Sign out of Stube Photos?'), findsNothing);
      expect(
        find.byKey(const ValueKey<String>('photos-settings')),
        findsOneWidget,
      );
      final pickerChoice = tester
          .widget<ListTile>(
            find.descendant(
              of: find.byKey(
                ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
              ),
              matching: find.byType(ListTile),
            ),
          )
          .onTap!;
      final pickerNavigator = tester.state<NavigatorState>(
        find.byType(Navigator),
      );
      final choicePopsBefore = observer.pops;
      final choiceRemovesBefore = observer.removes;
      final choicePushesBefore = observer.pushes;
      pickerNavigator.pop();
      pickerChoice();
      expect(observer.pops, choicePopsBefore + 1);
      expect(observer.removes, choiceRemovesBefore);
      expect(observer.pushes, choicePushesBefore);
      expect(choiceCalls, 0);
      expect(signOutCalls, 0);
      expect(find.text('Sign out of Stube Photos?'), findsNothing);
      await tester.pumpAndSettle();
      expect(observer.pops, choicePopsBefore + 1);
      expect(observer.removes, choiceRemovesBefore);
      expect(observer.pushes, choicePushesBefore);

      await tester.tap(find.byType(IconButton));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey<String>('photos-settings')),
        findsOneWidget,
      );
      final stalePickerSignOut = tester
          .widget<ListTile>(find.widgetWithText(ListTile, 'Sign out'))
          .onTap!;
      final signOutNavigator = tester.state<NavigatorState>(
        find.byType(Navigator),
      );
      final signOutPopsBefore = observer.pops;
      final signOutRemovesBefore = observer.removes;
      final signOutPushesBefore = observer.pushes;
      signOutNavigator.pop();
      stalePickerSignOut();
      expect(observer.pops, signOutPopsBefore + 1);
      expect(observer.removes, signOutRemovesBefore);
      expect(observer.pushes, signOutPushesBefore);
      expect(signOutCalls, 0);
      expect(find.text('Sign out of Stube Photos?'), findsNothing);
      await tester.pumpAndSettle();
      expect(observer.pops, signOutPopsBefore + 1);
      expect(observer.removes, signOutRemovesBefore);
      expect(observer.pushes, signOutPushesBefore);

      setHost!(() => composeLibrary = false);
      await tester.pumpAndSettle();
      final inlineSignOut = tester
          .widget<TextButton>(find.widgetWithText(TextButton, 'Sign out'))
          .onPressed!;
      final routesBeforeConfirmation = observer.pushes;
      inlineSignOut();
      inlineSignOut();
      await tester.pumpAndSettle();
      expect(observer.pushes, routesBeforeConfirmation + 1);
      expect(find.text('Sign out of Stube Photos?'), findsOneWidget);
      final staleConfirmation = tester
          .widget<FilledButton>(find.widgetWithText(FilledButton, 'Sign out'))
          .onPressed!;
      final routesWithConfirmation = observer.pushes;
      final confirmationNavigator = tester.state<NavigatorState>(
        find.byType(Navigator),
      );
      final popsBeforeConfirmation = observer.pops;
      final removesBeforeConfirmation = observer.removes;
      confirmationNavigator.pop();
      staleConfirmation();
      expect(observer.pops, popsBeforeConfirmation + 1);
      expect(observer.removes, removesBeforeConfirmation);
      expect(observer.pushes, routesWithConfirmation);
      expect(signOutCalls, 0);
      await tester.pumpAndSettle();
      expect(find.text('Sign out of Stube Photos?'), findsNothing);

      final pendingInlineSignOut = tester
          .widget<TextButton>(find.widgetWithText(TextButton, 'Sign out'))
          .onPressed!;
      pendingInlineSignOut();
      await tester.pumpAndSettle();
      expect(find.text('Sign out of Stube Photos?'), findsOneWidget);
      final pendingConfirmation = tester
          .widget<FilledButton>(find.widgetWithText(FilledButton, 'Sign out'))
          .onPressed!;
      final routesWithPendingConfirmation = observer.pushes;

      setHost!(() => showScreen = false);
      await tester.pumpAndSettle();
      expect(find.text('Sign out of Stube Photos?'), findsNothing);
      expect(
        tester.state<NavigatorState>(find.byType(Navigator)).mounted,
        isTrue,
      );

      expect(staleAccountLaunch, returnsNormally);
      expect(staleSwitchLaunch, returnsNormally);
      expect(staleInlineSignOut, returnsNormally);
      expect(staleConfirmation, returnsNormally);
      expect(pendingConfirmation, returnsNormally);
      await tester.pumpAndSettle();
      expect(observer.pushes, routesWithPendingConfirmation);
      expect(signOutCalls, 0);
      expect(choiceCalls, 0);
      expect(tester.takeException(), isNull);
      client.close();
    },
  );

  testWidgets('desktop_page_down_from_account_targets_real_owner_album_list', (
    tester,
  ) async {
    platform(TargetPlatform.windows);
    tester.view.physicalSize = const Size(1280, 900);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final semantics = tester.ensureSemantics();
    final fixture = await _phone(tester);
    final albums = [
      for (var index = 0; index < 40; index++)
        {
          'count': 0,
          'description': '',
          'id':
              '00000000-0000-7000-8000-${(index + 100).toRadixString(16).padLeft(12, '0')}',
          'role': 'owner',
          'shared': false,
          'title': 'Desktop album $index',
          'updated_at': '2026-01-01T00:00:00Z',
        },
    ];
    final client = MockClient((request) async {
      if (request.url.path == '/api/photos/v1/albums') {
        return http.Response(
          jsonEncode({'items': albums, 'next_cursor': null}),
          200,
          headers: {'content-type': 'application/json'},
        );
      }
      return http.Response('{}', 404);
    });
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: SignedInScreen(
          session: fixture.alex,
          httpClient: NoHouseholdOwner(client),
          isSessionActive: (_) => true,
          onAuthenticationFailure: (_) async {},
          retryDeadline: (_) => null,
          onRetryAfter: (_, _) {},
          libraryContentBuilder: _library,
        ),
      ),
    );
    final libraryScroll = find.descendant(
      of: find.byKey(const ValueKey<String>('photos-library-scroll')),
      matching: verticalScrollable,
    );
    await tester.drag(libraryScroll, const Offset(0, -600));
    await tester.pumpAndSettle();
    final libraryOffset = tester
        .state<ScrollableState>(libraryScroll)
        .position
        .pixels;
    final libraryPosition = tester
        .state<ScrollableState>(libraryScroll)
        .position;
    expect(libraryOffset, greaterThan(0));

    await tester.tap(
      find.descendant(
        of: find.byType(NavigationRail),
        matching: find.text('Albums'),
      ),
    );
    await tester.pumpAndSettle();
    await tester.pumpAndSettle();
    expect(find.text('Desktop album 39'), findsOneWidget);
    final albumScroll = _albumListScroll();
    expect(albumScroll, findsOneWidget);

    final account = find.byTooltip('Account');
    for (var index = 0; index < 20; index++) {
      if (tester.getSemantics(account).flagsCollection.isFocused ==
          Tristate.isTrue) {
        break;
      }
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
    }
    expect(
      tester.getSemantics(account).flagsCollection.isFocused,
      Tristate.isTrue,
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.pageDown);
    await tester.pumpAndSettle();

    expect(
      tester.state<ScrollableState>(albumScroll).position.pixels,
      greaterThan(0),
    );
    expect(libraryPosition.pixels, libraryOffset);
    expect(tester.takeException(), isNull);
    semantics.dispose();
    client.close();
  });

  testWidgets('photos_library_includes_unalbumed_library_grants', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    _size(tester);
    final fixture = await _phone(tester);
    final requests = <http.Request>[];
    final client = _grantsClient(requests, withAlbum: false);
    await _start(tester, fixture, client);
    await settle(
      tester,
      done: () =>
          _libraryTileIds(tester).contains(_unalbumed) &&
          _thumbnailRequests(requests, _unalbumed).isNotEmpty,
    );

    expect(_libraryTileIds(tester), {_unalbumed});
    expect(_thumbnailRequests(requests, _unalbumed), isNotEmpty);
    expect(
      requests.where((request) => request.url.path.endsWith('/albums')),
      isEmpty,
      reason: 'the grant alone puts the asset in Library',
    );
    _expectDiscoveryOrigins({home});
    client.close();
  });

  testWidgets('photos_library_omits_album_only_access', (tester) async {
    platform(TargetPlatform.android);
    _size(tester);
    final fixture = await _phone(tester);
    final requests = <http.Request>[];
    final client = _grantsClient(requests, withAlbum: true);
    await _start(tester, fixture, client);
    await settle(
      tester,
      done: () =>
          _libraryTileIds(tester).contains(_unalbumed) &&
          _thumbnailRequests(requests, _unalbumed).isNotEmpty,
    );
    expect(_thumbnailRequests(requests, _albumOnly), isEmpty);

    await _selectDestination(tester, 'Albums');
    await settle(tester, done: () => find.text('Family').evaluate().isNotEmpty);
    await tester.ensureVisible(find.text('Family'));
    await tester.pump();
    await tester.tap(find.text('Family'));
    await settle(
      tester,
      done: () => requests.any(
        (request) =>
            request.url.path ==
            '/api/photos/v1/albums/018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4a1/assets',
      ),
    );
    await tester.pumpAndSettle();
    final albumPhase = _thumbnailRequests(requests, _albumOnly).length;
    expect(albumPhase, greaterThan(0));

    await _selectDestination(tester, 'Library');
    final indexReads = _bucketReads(requests);
    var refreshed = false;
    unawaited(
      tester
          .widget<RefreshIndicator>(find.byType(RefreshIndicator))
          .onRefresh()
          .then((_) => refreshed = true),
    );
    await settle(tester, done: () => refreshed);
    await tester.pumpAndSettle();

    expect(_bucketReads(requests), greaterThan(indexReads));
    expect(_libraryTileIds(tester), {_unalbumed});
    expect(_thumbnailRequests(requests, _albumOnly), hasLength(albumPhase));
    expect(_thumbnailRequests(requests, _unalbumed), isNotEmpty);
    _expectDiscoveryOrigins({home});
    client.close();
  });
}

Future<_AppFixture> _phone(
  WidgetTester tester, {
  http.Client? tokenClient,
}) async {
  final phone = (await tester.runAsync(Phone.create))!;
  addTearDown(phone.dispose);
  final accounts = await tester.runAsync(() async {
    final second = serverAt(_secondServer, name: 'Second server');
    final servers = [serverAt(home, name: 'Home server'), second];
    final sessionManager = tokenClient == null
        ? phone.sessions()
        : AccountSessions(
            base: phone.accounts,
            secrets: phone.secrets,
            hooks: const AccountSignOutHooks.none(),
            httpClient: tokenClient,
          );
    await phone.accounts.create(recursive: true);
    await FileServerStorage(File('${phone.root.path}/servers.json'))
        .save(servers);
    final alexResult = await sessionManager.adopt(servers.first, signedIn());
    final alex = (alexResult as SessionAdopted).session;
    final beaResult = await sessionManager.adopt(
      second,
      signedIn(
        account: 'stube:identity:account:bea',
        name: 'Bea',
        refresh: 'refresh-bea',
        sid: 'session-bea',
      ),
    );
    phone.accountsSelectionFile.writeAsStringSync(
      jsonEncode({'account': alex.record.accountKey, 'pendingServer': null}),
    );
    return [alex, (beaResult as SessionAdopted).session];
  });
  return _AppFixture(phone, accounts![0], accounts[1]);
}

const _unalbumed = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
const _albumOnly = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4e1';
const _pixelPng =
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==';

http.Response _okJson(Object body) => http.Response(
  jsonEncode(body),
  200,
  headers: {'content-type': 'application/json'},
);

Map<String, Object?> _timelineItem(String id) => {
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id': id,
  'kind': 'photo',
  'taken_local': '2026-07-05T23:30:00',
  'thumb_v': 'v1',
};

/// Library grants only [_unalbumed]; [_albumOnly] is reachable only through
/// the Family album.
http.Client _grantsClient(
  List<http.Request> requests, {
  required bool withAlbum,
}) => MockClient((request) async {
  _record(requests, request);
  final path = request.url.path;
  if (path == '/api/photos/v1/timeline/buckets') {
    return _okJson({
      'buckets': [
        {'count': 1, 'etag': 'july', 'key': '2026-07'},
      ],
    });
  }
  if (path == '/api/photos/v1/timeline/buckets/2026-07') {
    return _okJson({
      'items': [_timelineItem(_unalbumed)],
    });
  }
  if (path.contains('/thumbnail/')) {
    return http.Response.bytes(
      base64Decode(_pixelPng),
      200,
      headers: {'content-type': 'image/png'},
    );
  }
  if (path == '/api/photos/v1/albums') {
    return _okJson({
      'items': [
        if (withAlbum)
          {
            'count': 1,
            'description': '',
            'id': 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4a1',
            'role': 'owner',
            'shared': false,
            'title': 'Family',
            'updated_at': '2026-01-01T00:00:00Z',
          },
      ],
      'next_cursor': null,
    });
  }
  if (path ==
      '/api/photos/v1/albums/018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4a1/assets') {
    return _okJson({
      'items': [_timelineItem(_albumOnly)],
      'next_cursor': null,
    });
  }
  return http.Response('{}', 404);
});

List<http.Request> _thumbnailRequests(List<http.Request> requests, String id) =>
    [
      for (final request in requests)
        if (request.url.path.contains('/thumbnail/') &&
            request.url.pathSegments.contains(id.split(':').last))
          request,
    ];

Set<String> _libraryTileIds(WidgetTester tester) => {
  for (final tile in tester.widgetList<StubeMediaTile>(
    find.descendant(
      of: find.byType(PhotosLibraryScreen, skipOffstage: false),
      matching: find.byType(StubeMediaTile, skipOffstage: false),
    ),
  ))
    tile.item.id,
};

int _bucketReads(List<http.Request> requests) => requests
    .where((request) => request.url.path == '/api/photos/v1/timeline/buckets')
    .length;

/// MockClient hands its handler a finalized request, which cannot be sent again.
http.Response _unauthorized() => http.Response(
  jsonEncode({
    'type': 'urn:stube:problem:unauthenticated',
    'title': 'Sign in required',
    'status': 401,
  }),
  401,
  headers: {'content-type': 'application/problem+json'},
);

http.Response _albumsPage() => http.Response(
  jsonEncode({
    'items': [
      {
        'count': 2,
        'description': '',
        'id': 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4a1',
        'role': 'owner',
        'shared': false,
        'title': 'Family',
        'updated_at': '2026-01-01T00:00:00Z',
      },
    ],
    'next_cursor': null,
  }),
  200,
  headers: {'content-type': 'application/json'},
);

/// A fresh request with [request]'s contents: a `MockClient` hands its handler a finalized
/// one, which cannot be sent again.
http.Request _copy(http.Request request) =>
    http.Request(request.method, request.url)
      ..headers.addAll(request.headers)
      ..bodyBytes = request.bodyBytes;

Future<http.Response> _forward(
  FakeServer identity,
  http.Request request,
) async => http.Response.fromStream(await identity.client.send(_copy(request)));

http.Client _libraryAuthClient(FakeServer identity) =>
    MockClient((request) async {
      if (request.url.path == '/api/photos/v1/timeline/buckets') {
        return http.Response(
          jsonEncode({
            'type': 'urn:stube:problem:unauthenticated',
            'title': 'Sign in required',
            'status': 401,
          }),
          401,
          headers: {'content-type': 'application/problem+json'},
        );
      }
      if (request.url.path == '/oauth/token' &&
          request.bodyFields['grant_type'] == 'refresh_token') {
        return http.Response(
          jsonEncode({'error': 'invalid_grant'}),
          400,
          headers: {'content-type': 'application/json'},
        );
      }
      return _forward(identity, request);
    });

Future<void> _start(
  WidgetTester tester,
  _AppFixture fixture,
  http.Client client, {
  BrowserAuthenticator? browser,
  Widget Function(AccountSession session)? libraryContentBuilder,
  List<AccountSession>? sessions,
  String? failRestoreAccount,
  void Function(_Sessions sessions)? onSessions,
  void Function(String code)? selectionLog,
}) async {
  await tester.pumpWidget(
    StubeApp(
      httpClient: NoNewCounts(NoHouseholdOwner(client)),
      browser: browser,
      selectionLog: selectionLog,
      openStorage: fixture.phone.open,
      secrets: fixture.phone.secrets,
      createSessions: (base) {
        final created = _Sessions(
          base,
          fixture.phone.secrets,
          sessions ?? [fixture.alex, fixture.bea],
        )..failRestoreAccount = failRestoreAccount;
        onSessions?.call(created);
        return created;
      },
      libraryContentBuilder: libraryContentBuilder,
    ),
  );
  await settle(
    tester,
    done: () =>
        find.text('Signed in as Alex').evaluate().isNotEmpty ||
        find.text('Library for Alex').evaluate().isNotEmpty ||
        find.byType(PhotosLibraryNavigation).evaluate().isNotEmpty,
  );
}

Widget _library(AccountSession session) => ListView.builder(
  key: const ValueKey<String>('photos-library-scroll'),
  itemCount: 80,
  itemBuilder: (_, index) => SizedBox(
    height: 80,
    child: Center(
      child: Text(
        index == 0
            ? 'Library for ${session.record.name}'
            : '${session.record.name} photo $index',
      ),
    ),
  ),
);

Future<void> _selectDestination(WidgetTester tester, String label) async {
  await tester.tap(
    find.descendant(of: find.byType(NavigationBar), matching: find.text(label)),
  );
  // Albums loads on opening, and a test may hold its answer back.
  await tester.pump();
  await tester.pump(const Duration(seconds: 1));
}

void _size(WidgetTester tester) {
  tester.view.physicalSize = const Size(390, 844);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
}
