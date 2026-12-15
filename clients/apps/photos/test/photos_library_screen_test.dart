import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_month_loader.dart';
import 'package:photos/photos_library_screen.dart';
import 'package:photos/photos_library_status.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

void main() {
  late Directory locks;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-library-screen');
  });

  tearDown(() => locks.delete(recursive: true));

  Future<AccountSession> session(WidgetTester tester) async {
    final server = serverAt(home);
    final tokens = TokenManager.forAccount(
      server: server.origin,
      accountId: subject,
      secrets: FakeSecrets(),
      httpClient: silentNetwork(),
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
          sessionId: 'synthetic-session',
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

  Widget app(PhotosLibraryScreen screen) => MaterialApp(
    theme: StubeTheme.light(),
    home: Scaffold(body: screen),
  );

  PhotosTimelineBucketList buckets(List<String> keys) =>
      PhotosTimelineBucketList.fromJson({
        'buckets': [
          for (final key in keys) {'count': 1, 'etag': 'etag-$key', 'key': key},
        ],
      });

  PhotosTimelineBucketContents month(List<String> ids, String key) =>
      PhotosTimelineBucketContents.fromJson({
        'items': [
          for (final id in ids)
            {
              'archived': false,
              'favourite': false,
              'has_motion': false,
              'id': id,
              'kind': 'photo',
              'taken_local': '$key-05T23:30:00',
              'thumb_v': 'synthetic-v1',
            },
        ],
      });

  PhotosLibraryScreen screen({
    required AccountSession session,
    required PhotosLibraryReadBuckets readBuckets,
    required PhotosLibraryReadMonth readMonth,
    required PhotosLibraryMonthRenderer renderMonth,
    bool Function(AccountSession)? isSessionActive,
    int Function()? refreshGeneration,
    DateTime Function()? now,
    int refreshRequest = 0,
  }) => PhotosLibraryScreen(
    session: session,
    createLoader: (activeSession) => PhotosLibraryMonthLoader(
      readBuckets: readBuckets,
      readMonth: readMonth,
      isSessionCurrent: () => (isSessionActive ?? (_) => true)(activeSession),
      refreshGeneration: refreshGeneration ?? () => 1,
    ),
    isSessionActive: isSessionActive ?? (_) => true,
    renderMonth: renderMonth,
    now: now,
    refreshRequest: refreshRequest,
  );

  Future<void> pumpUpdates(WidgetTester tester) async {
    for (var i = 0; i < 6; i++) {
      await tester.pump();
    }
  }

  Future<void> retryAfterOlderRecheckFailure(
    WidgetTester tester, {
    required bool repopulateJuneOnRetry,
  }) async {
    final activeSession = await session(tester);
    var indexReads = 0;
    var juneReads = 0;
    var mayReads = 0;
    final callbacks = <VoidCallback>[];
    const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
    const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
    const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06', '2026-05']);
          },
          readMonth: (key) {
            if (key == '2026-07') return Future.value(month([julyId], key));
            if (key == '2026-06') {
              juneReads++;
              if (juneReads == 2) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:unavailable',
                  title: 'Month unavailable',
                  status: 503,
                );
              }
              if (juneReads == 3 && repopulateJuneOnRetry) {
                return Future.value(month([juneId], key));
              }
              return Future.value(month(const [], key));
            }
            mayReads++;
            return Future.value(month([mayId], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      ),
    );
    await pumpUpdates(tester);
    callbacks.last();
    await pumpUpdates(tester);

    expect(indexReads, 2);
    expect(juneReads, 2);
    expect(find.text('Retry'), findsOneWidget);
    await tester.tap(find.text('Retry'));
    await pumpUpdates(tester);

    if (repopulateJuneOnRetry) {
      expect(indexReads, 2);
      expect(juneReads, 3);
      expect(mayReads, 0);
      expect(find.text('Rendered 2026-06'), findsOneWidget);
      expect(find.text(juneId), findsOneWidget);
    } else {
      expect(indexReads, 3);
      expect(juneReads, 4);
      expect(mayReads, 1);
      expect(find.text('Rendered 2026-05'), findsOneWidget);
      expect(find.text(mayId), findsOneWidget);
    }
    expect(find.text('Retry'), findsNothing);
  }

  Future<void> retryAfterOlderCandidateFailure(
    WidgetTester tester, {
    required bool repopulateMayOnRetry,
  }) async {
    final activeSession = await session(tester);
    var indexReads = 0;
    var mayReads = 0;
    var aprilReads = 0;
    final callbacks = <VoidCallback>[];
    const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
    const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
    const aprilId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d8';
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06', '2026-05', '2026-04']);
          },
          readMonth: (key) {
            if (key == '2026-07') return Future.value(month([julyId], key));
            if (key == '2026-06') return Future.value(month(const [], key));
            if (key == '2026-05') {
              mayReads++;
              if (mayReads == 1) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:unavailable',
                  title: 'Month unavailable',
                  status: 503,
                );
              }
              if (mayReads == 2 && repopulateMayOnRetry) {
                return Future.value(month([mayId], key));
              }
              return Future.value(month(const [], key));
            }
            aprilReads++;
            return Future.value(month([aprilId], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      ),
    );
    await pumpUpdates(tester);
    callbacks.last();
    await pumpUpdates(tester);

    expect(indexReads, 2);
    expect(mayReads, 1);
    expect(find.text('Retry'), findsOneWidget);
    await tester.tap(find.text('Retry'));
    await pumpUpdates(tester);

    if (repopulateMayOnRetry) {
      expect(indexReads, 2);
      expect(mayReads, 2);
      expect(aprilReads, 0);
      expect(find.text('Rendered 2026-05'), findsOneWidget);
      expect(find.text(mayId), findsOneWidget);
    } else {
      expect(indexReads, 3);
      expect(mayReads, 3);
      expect(aprilReads, 1);
      expect(find.text('Rendered 2026-04'), findsOneWidget);
      expect(find.text(aprilId), findsOneWidget);
    }
  }

  Future<void> exhaustedTraversalRetryCase(
    WidgetTester tester, {
    required bool discovery,
    required bool repopulateCandidate,
    required bool tryFreshOlder,
  }) async {
    final activeSession = await session(tester);
    final reads = <String, int>{};
    final callbacks = <VoidCallback>[];
    const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
    const marchId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4da';
    const aprilId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4dc';
    const februaryId =
        'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4db';
    final retryMonth = discovery ? '2026-04' : '2026-03';
    final retryId = discovery ? aprilId : marchId;
    var indexReads = 0;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          readBuckets: () async {
            indexReads++;
            return buckets([
              '2026-07',
              '2026-06',
              '2026-05',
              '2026-04',
              '2026-03',
              '2026-02',
            ]);
          },
          readMonth: (key) {
            final count = reads.update(
              key,
              (value) => value + 1,
              ifAbsent: () => 1,
            );
            switch (key) {
              case '2026-07':
                return Future.value(
                  month(discovery ? const [] : [julyId], key),
                );
              case '2026-06':
              case '2026-05':
                return Future.value(month(const [], key));
              case '2026-04':
                if (!discovery) return Future.value(month(const [], key));
                if (count == 1) {
                  throw const StubeProblem(
                    type: 'urn:stube:problem:unavailable',
                    title: 'Month unavailable',
                    status: 503,
                  );
                }
                return Future.value(
                  month(repopulateCandidate ? [retryId] : const [], key),
                );
              case '2026-03':
                if (!discovery && count == 1) {
                  throw const StubeProblem(
                    type: 'urn:stube:problem:unavailable',
                    title: 'Month unavailable',
                    status: 503,
                  );
                }
                return Future.value(
                  month(
                    !discovery && repopulateCandidate ? [retryId] : const [],
                    key,
                  ),
                );
              default:
                return Future.value(month([februaryId], key));
            }
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      ),
    );
    await pumpUpdates(tester);
    if (!discovery) {
      callbacks.last();
      await pumpUpdates(tester);
    }

    expect(indexReads, 4);
    expect(reads[retryMonth], 1);
    expect(find.text('Retry'), findsOneWidget);
    await tester.tap(find.text('Retry'));
    await pumpUpdates(tester);

    expect(indexReads, 4);
    expect(reads[retryMonth], 2);
    if (repopulateCandidate) {
      expect(find.text('Rendered $retryMonth'), findsOneWidget);
      expect(find.text(retryId), findsOneWidget);
      if (!discovery) expect(reads['2026-02'], isNull);
    } else {
      expect(find.text('No photos in this month'), findsOneWidget);
      if (tryFreshOlder) {
        await tester.tap(find.text('Older'));
        await pumpUpdates(tester);
        expect(indexReads, discovery ? 5 : 4);
        expect(reads['2026-02'], 1);
        expect(find.text('Rendered 2026-02'), findsOneWidget);
        expect(find.text(februaryId), findsOneWidget);
      }
    }
  }

  Future<void> retryAfterRemovedJuneCase(
    WidgetTester tester, {
    required bool changeGeneration,
  }) async {
    final activeSession = await session(tester);
    var refreshGeneration = 1;
    var indexReads = 0;
    var julyReads = 0;
    var juneReads = 0;
    var mayReads = 0;
    const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          refreshGeneration: () => refreshGeneration,
          readBuckets: () async {
            indexReads++;
            if (indexReads == 3) {
              throw const StubeProblem(
                type: 'urn:stube:problem:unavailable',
                title: 'Index unavailable',
                status: 503,
              );
            }
            return buckets(
              indexReads >= 4
                  ? ['2026-07', '2026-05']
                  : ['2026-07', '2026-06', '2026-05'],
            );
          },
          readMonth: (key) {
            switch (key) {
              case '2026-07':
                julyReads++;
                return Future.value(month(const [], key));
              case '2026-06':
                juneReads++;
                return Future.value(month(const [], key));
              default:
                mayReads++;
                return Future.value(month([mayId], key));
            }
          },
          renderMonth: (_, key, items, loadOlder) => ListView(
            children: [
              Text('Rendered $key'),
              for (final item in items) Text(item.id),
              TextButton(onPressed: loadOlder, child: const Text('Older')),
            ],
          ),
        ),
      ),
    );
    await pumpUpdates(tester);
    expect(indexReads, 3);
    expect(julyReads, 2);
    expect(juneReads, 1);
    expect(mayReads, 0);
    expect(find.text('Photos is unavailable'), findsOneWidget);

    if (changeGeneration) refreshGeneration++;
    await tester.tap(find.text('Retry'));
    await pumpUpdates(tester);
    expect(indexReads, 4);
    expect(julyReads, 3);
    expect(juneReads, 1);
    expect(mayReads, 0);
    expect(find.text('No photos in this month'), findsOneWidget);
    expect(find.text('Older'), findsOneWidget);
    expect(find.text('Rendered 2026-05'), findsNothing);

    await tester.tap(find.text('Older'));
    await pumpUpdates(tester);
    expect(indexReads, 4);
    expect(mayReads, 1);
    expect(find.text('Rendered 2026-05'), findsOneWidget);
    expect(find.text(mayId), findsOneWidget);
  }

  Future<void> exhaustedFirstReadCase(
    WidgetTester tester, {
    required bool discovery,
    required bool olderAvailable,
  }) async {
    final activeSession = await session(tester);
    final heldMonth = Completer<PhotosTimelineBucketContents>();
    final reads = <String, int>{};
    final callbacks = <VoidCallback>[];
    var indexReads = 0;
    final finalMonth = discovery ? '2026-04' : '2026-03';
    final olderMonth = discovery ? '2026-03' : '2026-02';
    const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
    const marchId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4da';
    const februaryId =
        'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4db';
    final monthKeys = olderAvailable
        ? ['2026-07', '2026-06', '2026-05', '2026-04', '2026-03', '2026-02']
        : ['2026-07', '2026-06', '2026-05', '2026-04'];
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          readBuckets: () async {
            indexReads++;
            return buckets(monthKeys);
          },
          readMonth: (key) {
            reads.update(key, (value) => value + 1, ifAbsent: () => 1);
            if (key == finalMonth) return heldMonth.future;
            if (key == '2026-07') {
              return Future.value(month(discovery ? const [] : [julyId], key));
            }
            if (key == '2026-03') {
              return Future.value(month([marchId], key));
            }
            if (key == '2026-02') {
              return Future.value(month([februaryId], key));
            }
            return Future.value(month(const [], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      ),
    );
    await pumpUpdates(tester);
    if (!discovery) {
      callbacks.last();
      await pumpUpdates(tester);
    }
    expect(indexReads, 4);
    expect(reads[finalMonth], 1);
    expect(find.text('Loading your library'), findsOneWidget);
    expect(find.text('Retry'), findsNothing);

    heldMonth.complete(month(const [], finalMonth));
    await pumpUpdates(tester);
    expect(indexReads, 4);
    expect(reads[finalMonth], 1);
    expect(reads[olderMonth], isNull);
    expect(find.text('No photos in this month'), findsOneWidget);
    expect(find.text('Older'), olderAvailable ? findsOneWidget : findsNothing);

    if (olderAvailable) {
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(reads[olderMonth], 1);
      expect(find.text('Rendered $olderMonth'), findsOneWidget);
      expect(find.text(discovery ? marchId : februaryId), findsOneWidget);
    }
  }

  testWidgets(
    'photos_library_screen_loads_newest_server_ordered_granted_items',
    (tester) async {
      final activeSession = await session(tester);
      final ids = <String>[];
      final monthKeys = <String>[];
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async => buckets(['2026-07', '2026-06']),
            readMonth: (key) async => month([
              'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7',
              'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
            ], key),
            renderMonth: (context, key, items, loadOlder) {
              monthKeys.add(key);
              ids
                ..clear()
                ..addAll(items.map((item) => item.id));
              return ListView(
                children: [
                  Text('Rendered $key'),
                  for (final id in ids) Text(id),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);

      expect(find.text('Rendered 2026-07'), findsOneWidget);
      expect(monthKeys.last, '2026-07');
      expect(ids, [
        'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7',
        'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
      ]);
    },
  );

  testWidgets(
    'photos_library_screen_empty_month_with_neighbors_is_not_library_empty',
    (tester) async {
      final activeSession = await session(tester);
      var renderedKey = '';
      var renderedCount = -1;
      final readKeys = <String>[];
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async => buckets(['2026-07', '2026-06']),
            readMonth: (key) async {
              readKeys.add(key);
              return month(const [], key);
            },
            renderMonth: (context, key, items, loadOlder) {
              renderedKey = key;
              renderedCount = items.length;
              return ListView(children: [Text('Month $key: ${items.length}')]);
            },
          ),
        ),
      );
      await pumpUpdates(tester);

      expect(find.text('No photos yet'), findsNothing);
      expect(find.text('No photos in this month'), findsOneWidget);
      expect(readKeys, contains('2026-06'));
      expect(find.text('Older'), findsNothing);
      expect(renderedKey, isEmpty);
      expect(renderedCount, -1);
    },
  );

  testWidgets('photos_library_screen_empty_requires_an_empty_index', (
    tester,
  ) async {
    final activeSession = await session(tester);
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          readBuckets: () async => buckets(const []),
          readMonth: (key) async => month([
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
          ], key),
          renderMonth: (_, _, _, _) => const SizedBox.shrink(),
        ),
      ),
    );
    await pumpUpdates(tester);

    expect(find.text('No photos yet'), findsOneWidget);
  });

  testWidgets('photos_library_screen_scoped_401_clears_without_sign_out', (
    tester,
  ) async {
    final activeSession = await session(tester);
    var indexReads = 0;
    const assetId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
    PhotosLibraryScreen screenFor(int refreshRequest) => screen(
      session: activeSession,
      refreshRequest: refreshRequest,
      readBuckets: () async {
        indexReads++;
        if (indexReads == 1) return buckets(['2026-07']);
        if (indexReads == 2) {
          throw const StubeProblem(
            type: 'urn:stube:problem:forbidden',
            title: 'No access',
            status: 403,
          );
        }
        throw const StubeProblem(
          type: 'urn:stube:problem:unauthenticated',
          title: 'Sign in required',
          status: 401,
        );
      },
      readMonth: (key) async => month([assetId], key),
      renderMonth: (_, key, items, _) => ListView(
        children: [Text('Month $key'), for (final item in items) Text(item.id)],
      ),
    );
    await tester.pumpWidget(app(screenFor(0)));
    await pumpUpdates(tester);
    expect(find.text(assetId), findsOneWidget);

    await tester.pumpWidget(app(screenFor(1)));
    await pumpUpdates(tester);
    expect(find.text('No access to Photos'), findsOneWidget);
    expect(find.text(assetId), findsNothing);
    expect(find.text('Retry'), findsNothing);

    await tester.pumpWidget(app(screenFor(2)));
    await pumpUpdates(tester);

    expect(find.text('Sign in again to view your library.'), findsOneWidget);
    expect(find.text(assetId), findsNothing);
    expect(find.text('Sign out'), findsNothing);
    expect(find.text('Retry'), findsNothing);
  });

  testWidgets('photos_library_screen_retries_only_the_failed_month', (
    tester,
  ) async {
    final activeSession = await session(tester);
    var indexReads = 0;
    var monthReads = 0;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) async {
            monthReads++;
            if (monthReads == 1) {
              throw const StubeProblem(
                type: 'urn:stube:problem:unavailable',
                title: 'Synthetic month outage',
                status: 503,
              );
            }
            return month([
              'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
            ], key);
          },
          renderMonth: (context, key, items, loadOlder) => ListView(
            children: [
              Text('Rendered $key'),
              for (final item in items) Text(item.id),
            ],
          ),
        ),
      ),
    );
    await pumpUpdates(tester);

    expect(find.text('Photos is unavailable'), findsOneWidget);
    await tester.tap(find.text('Retry'));
    await pumpUpdates(tester);

    expect(indexReads, 1);
    expect(monthReads, 2);
    expect(find.text('Rendered 2026-07'), findsOneWidget);
  });

  testWidgets('photos_library_screen_revalidates_month_not_found_once', (
    tester,
  ) async {
    final activeSession = await session(tester);
    var indexReads = 0;
    var monthReads = 0;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) async {
            monthReads++;
            throw const StubeProblem(
              type: 'urn:stube:problem:not-found',
              title: 'Synthetic missing month',
              status: 404,
            );
          },
          renderMonth: (_, _, _, _) => const SizedBox.shrink(),
        ),
      ),
    );
    await pumpUpdates(tester);

    expect(indexReads, 2);
    expect(monthReads, 2);
    expect(find.text('Month no longer available'), findsOneWidget);
    expect(find.text('Retry'), findsOneWidget);
  });

  testWidgets('photos_library_screen_discards_results_after_session_loss', (
    tester,
  ) async {
    final activeSession = await session(tester);
    final response = Completer<PhotosTimelineBucketList>();
    var active = true;
    var rendered = false;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          isSessionActive: (_) => active,
          readBuckets: () => response.future,
          readMonth: (key) async => month(const [], key),
          renderMonth: (_, _, _, _) {
            rendered = true;
            return const SizedBox.shrink();
          },
        ),
      ),
    );
    await tester.pump();
    active = false;
    response.complete(buckets(['2026-07']));
    await pumpUpdates(tester);

    expect(rendered, isFalse);
    expect(find.text('Sign in again to view your library.'), findsOneWidget);
    expect(find.text('No photos yet'), findsNothing);
  });

  testWidgets('photos_library_screen_reloads_after_generation_change', (
    tester,
  ) async {
    final activeSession = await session(tester);
    final staleIndex = Completer<PhotosTimelineBucketList>();
    var generation = 1;
    var indexReads = 0;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          refreshGeneration: () => generation,
          readBuckets: () {
            indexReads++;
            return indexReads == 1
                ? staleIndex.future
                : Future.value(buckets(['2026-07']));
          },
          readMonth: (key) async => month([
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
          ], key),
          renderMonth: (context, key, items, loadOlder) => ListView(
            children: [
              Text('Rendered $key'),
              for (final item in items) Text(item.id),
            ],
          ),
        ),
      ),
    );
    await tester.pump();
    generation++;
    staleIndex.complete(buckets(['2026-06']));
    await pumpUpdates(tester);

    expect(indexReads, 2);
    expect(find.text('Rendered 2026-06'), findsNothing);
    expect(find.text('Rendered 2026-07'), findsOneWidget);
  });

  testWidgets(
    'photos_library_screen_busy_refresh_waits_and_discards_the_old_index',
    (tester) async {
      final activeSession = await session(tester);
      final oldIndex = Completer<PhotosTimelineBucketList>();
      var indexReads = 0;
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () {
              indexReads++;
              return indexReads == 1
                  ? oldIndex.future
                  : Future.value(buckets(['2026-07']));
            },
            readMonth: (key) async => month([
              'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
            ], key),
            renderMonth: (_, key, items, _) => ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
              ],
            ),
          ),
        ),
      );
      await tester.pump();
      var refreshDone = false;
      final refresh = tester
          .state<RefreshIndicatorState>(find.byType(RefreshIndicator))
          .show()
          .then((_) => refreshDone = true);
      await tester.pump();
      expect(refreshDone, isFalse);

      oldIndex.complete(buckets(['2026-06']));
      await pumpUpdates(tester);
      await tester.pump(const Duration(seconds: 1));
      await refresh;

      expect(indexReads, 2);
      expect(find.text('Rendered 2026-07'), findsOneWidget);
      expect(find.text('Rendered 2026-06'), findsNothing);
    },
  );

  testWidgets('photos_library_screen_inactive_session_settles_queued_refresh', (
    tester,
  ) async {
    final activeSession = await session(tester);
    final heldIndex = Completer<PhotosTimelineBucketList>();
    var indexReads = 0;
    var active = true;
    Widget view() => app(
      screen(
        session: activeSession,
        isSessionActive: (_) => active,
        readBuckets: () {
          indexReads++;
          return indexReads == 1
              ? heldIndex.future
              : Future.value(buckets(['2026-07']));
        },
        readMonth: (key) async => month(const [], key),
        renderMonth: (_, _, _, _) => const SizedBox.shrink(),
      ),
    );
    await tester.pumpWidget(view());
    await tester.pump();
    var refreshDone = false;
    final refresh = tester
        .state<RefreshIndicatorState>(find.byType(RefreshIndicator))
        .show()
        .then((_) => refreshDone = true);
    await tester.pump();
    expect(refreshDone, isFalse);

    active = false;
    await tester.pumpWidget(view());
    await tester.pump(const Duration(seconds: 1));
    await pumpUpdates(tester);
    expect(refreshDone, isTrue);
    expect(indexReads, 1);
    expect(find.text('Sign in again to view your library.'), findsOneWidget);

    heldIndex.complete(buckets(['2026-06']));
    await pumpUpdates(tester);
    expect(indexReads, 1);
    expect(find.text('Sign in again to view your library.'), findsOneWidget);
    await refresh;
  });

  testWidgets(
    'photos_library_screen_same_session_loss_clears_and_regain_revalidates',
    (tester) async {
      final activeSession = await session(tester);
      var currentSession = activeSession;
      final restoredIndex = Completer<PhotosTimelineBucketList>();
      final supersededIndex = Completer<PhotosTimelineBucketList>();
      final acceptedAfterSupersession = Completer<PhotosTimelineBucketList>();
      final replacementIndex = Completer<PhotosTimelineBucketList>();
      var active = true;
      var indexReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      PhotosLibraryScreen view() => screen(
        session: currentSession,
        isSessionActive: (_) => active,
        readBuckets: () {
          indexReads++;
          return switch (indexReads) {
            1 => Future.value(buckets(['2026-07', '2026-06'])),
            2 => restoredIndex.future,
            3 => supersededIndex.future,
            4 => acceptedAfterSupersession.future,
            _ => replacementIndex.future,
          };
        },
        readMonth: (key) async =>
            month([key == '2026-07' ? julyId : juneId], key),
        renderMonth: (_, key, items, loadOlder) {
          callbacks.add(loadOlder);
          return ListView(
            children: [
              Text('Rendered $key'),
              for (final item in items) Text(item.id),
              TextButton(onPressed: loadOlder, child: const Text('Older')),
            ],
          );
        },
      );
      await tester.pumpWidget(app(view()));
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(find.text(juneId), findsOneWidget);
      expect(find.text('Rendered 2026-06'), findsOneWidget);

      active = false;
      await tester.pumpWidget(app(view()));
      expect(find.text(juneId), findsNothing);
      expect(find.text('Sign in again to view your library.'), findsOneWidget);

      active = true;
      await tester.pumpWidget(app(view()));
      await tester.pump();
      expect(indexReads, 2);
      expect(find.text(juneId), findsNothing);
      expect(find.text('Loading your library'), findsOneWidget);
      restoredIndex.complete(buckets(['2026-07', '2026-06']));
      await pumpUpdates(tester);

      expect(find.text('Rendered 2026-06'), findsOneWidget);
      expect(find.text(juneId), findsOneWidget);
      expect(find.text(julyId), findsNothing);

      final firstRefresh = tester
          .widget<RefreshIndicator>(find.byType(RefreshIndicator))
          .onRefresh();
      await tester.pump();
      final supersedingRefresh = tester
          .widget<RefreshIndicator>(find.byType(RefreshIndicator))
          .onRefresh();
      await pumpUpdates(tester);
      expect(find.text(juneId), findsNothing);
      expect(find.text('Loading your library'), findsOneWidget);
      supersededIndex.complete(buckets(['2026-07', '2026-06']));
      acceptedAfterSupersession.complete(buckets(['2026-07', '2026-06']));
      await pumpUpdates(tester);
      await firstRefresh;
      await supersedingRefresh;
      expect(find.text('Rendered 2026-06'), findsOneWidget);
      expect(find.text(juneId), findsOneWidget);

      final replacementSession = await session(tester);
      currentSession = replacementSession;
      await tester.pumpWidget(app(view()));
      await tester.pump();
      expect(find.text(juneId), findsNothing);
      expect(find.text('Loading your library'), findsOneWidget);
      replacementIndex.complete(buckets(['2026-07', '2026-06']));
      await pumpUpdates(tester);
      expect(find.text('Rendered 2026-07'), findsOneWidget);
      expect(find.text(julyId), findsOneWidget);
      expect(find.text(juneId), findsNothing);
    },
  );

  testWidgets('photos_library_screen_regain_revalidates_after_retry_after', (
    tester,
  ) async {
    final activeSession = await session(tester);
    var now = DateTime.utc(2026, 12, 15, 12);
    var indexReads = 0;
    var active = true;
    Widget view() => app(
      screen(
        session: activeSession,
        now: () => now,
        isSessionActive: (_) => active,
        readBuckets: () async {
          indexReads++;
          if (indexReads == 1) {
            throw const StubeProblem(
              type: 'urn:stube:problem:rate-limited',
              title: 'Slow down',
              status: 429,
              retryAfter: Duration(seconds: 30),
            );
          }
          return buckets(['2026-07']);
        },
        readMonth: (key) async => month([
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
        ], key),
        renderMonth: (_, key, _, _) => ListView(children: [Text(key)]),
      ),
    );
    await tester.pumpWidget(view());
    await pumpUpdates(tester);
    expect(indexReads, 1);

    active = false;
    await tester.pumpWidget(view());
    expect(find.text('Sign in again to view your library.'), findsOneWidget);
    active = true;
    await tester.pumpWidget(view());
    await pumpUpdates(tester);
    expect(indexReads, 1);
    expect(find.text('Loading your library'), findsOneWidget);

    now = now.add(const Duration(seconds: 31));
    await tester.pump(const Duration(seconds: 31));
    await pumpUpdates(tester);
    expect(indexReads, 2);
    expect(find.text('2026-07'), findsOneWidget);
  });

  testWidgets(
    'photos_library_screen_resume_clears_inactive_library_before_cooldown',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var juneReads = 0;
      var active = true;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      Widget view() => app(
        screen(
          session: activeSession,
          now: () => now,
          isSessionActive: (_) => active,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            juneReads++;
            if (juneReads == 1) {
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Slow down',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            }
            return Future.value(month(const [], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      );
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      final savedOlder = callbacks.last;
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(find.text(julyId), findsOneWidget);
      expect(juneReads, 1);

      active = false;
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await pumpUpdates(tester);
      expect(find.text(julyId), findsNothing);
      expect(find.text('Sign in again to view your library.'), findsOneWidget);
      savedOlder();
      await pumpUpdates(tester);
      expect(juneReads, 1);
      expect(indexReads, 1);

      active = true;
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      expect(find.text('Loading your library'), findsOneWidget);
      expect(find.text('No photos yet'), findsNothing);
      expect(find.text(julyId), findsNothing);
      expect(indexReads, 1);

      now = now.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 31));
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(find.text(julyId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_old_and_duplicate_older_callbacks_are_scoped',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var juneReads = 0;
      final juneBody = Completer<PhotosTimelineBucketContents>();
      final callbacks = <VoidCallback>[];
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              if (indexReads <= 2) {
                return buckets(['2026-07', '2026-06', '2026-05']);
              }
              throw const StubeProblem(
                type: 'urn:stube:problem:forbidden',
                title: 'No access to Photos',
                status: 403,
              );
            },
            readMonth: (key) {
              if (key == '2026-06') {
                juneReads++;
                return juneBody.future;
              }
              return Future.value(
                month([
                  'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
                ], key),
              );
            },
            renderMonth: (_, key, _, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(children: [Text('Rendered $key')]);
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      final stale = callbacks.last;
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            refreshRequest: 1,
            readBuckets: () async {
              indexReads++;
              if (indexReads == 2) {
                return buckets(['2026-07', '2026-06', '2026-05']);
              }
              throw const StubeProblem(
                type: 'urn:stube:problem:forbidden',
                title: 'No access to Photos',
                status: 403,
              );
            },
            readMonth: (key) async => month(const [], key),
            renderMonth: (_, key, _, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(children: [Text('Rendered $key')]);
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      stale();
      await tester.pump();
      expect(juneReads, 0);

      final current = callbacks.last;
      current();
      current();
      await tester.pump();
      expect(juneReads, 1);
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            refreshRequest: 2,
            readBuckets: () async => throw const StubeProblem(
              type: 'urn:stube:problem:forbidden',
              title: 'No access to Photos',
              status: 403,
            ),
            readMonth: (key) async => month(const [], key),
            renderMonth: (_, _, _, _) => const SizedBox.shrink(),
          ),
        ),
      );
      await pumpUpdates(tester);
      expect(find.text('No access to Photos'), findsOneWidget);
      juneBody.complete(month(const [], '2026-06'));
      await pumpUpdates(tester);
      expect(find.text('No access to Photos'), findsOneWidget);
      expect(find.text('Sign in again to view your library.'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_empty_revalidation_prunes_rows_and_keeps_neighbors_reachable',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var julyReads = 0;
      var olderLoads = 0;
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      Future<void> start(WidgetTester tester, int refreshRequest) async {
        await tester.pumpWidget(
          app(
            screen(
              session: activeSession,
              refreshRequest: refreshRequest,
              readBuckets: () async {
                indexReads++;
                return buckets(['2026-07', '2026-06']);
              },
              readMonth: (key) async {
                if (key == '2026-07') {
                  julyReads++;
                  return month(julyReads == 1 ? [julyId] : const [], key);
                }
                olderLoads++;
                return month([juneId], key);
              },
              renderMonth: (_, key, items, loadOlder) => ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              ),
            ),
          ),
        );
        await pumpUpdates(tester);
      }

      await start(tester, 0);
      expect(find.text(julyId), findsOneWidget);
      await start(tester, 1);
      expect(indexReads, 2);
      expect(find.text(julyId), findsNothing);
      expect(find.text('No photos yet'), findsNothing);
      expect(find.text('No photos in this month'), findsOneWidget);
      expect(find.text('Older'), findsOneWidget);
      expect(olderLoads, 0);
    },
  );

  testWidgets('photos_library_screen_empty_success_revalidates_index_once', (
    tester,
  ) async {
    final activeSession = await session(tester);
    final cases = <(String, List<String>, List<String>, String)>[
      (
        'newest month removed',
        ['2026-07', '2026-06'],
        ['2026-06'],
        'Rendered 2026-06',
      ),
      ('all months removed', ['2026-07'], [], 'No photos yet'),
      (
        'index unchanged',
        ['2026-07', '2026-06'],
        ['2026-07', '2026-06'],
        'Rendered 2026-06',
      ),
      (
        'sole empty bucket',
        ['2026-07'],
        ['2026-07'],
        'No photos in this month',
      ),
    ];
    for (final (label, initialKeys, refreshedKeys, expected) in cases) {
      var indexReads = 0;
      var julyReads = 0;
      var juneReads = 0;
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets(indexReads == 1 ? initialKeys : refreshedKeys);
            },
            readMonth: (key) async {
              if (key == '2026-07') {
                julyReads++;
                return month(const [], key);
              }
              juneReads++;
              return month([
                'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6',
              ], key);
            },
            renderMonth: (_, key, _, _) =>
                ListView(children: [Text('Rendered $key')]),
          ),
        ),
      );
      await pumpUpdates(tester);
      expect(indexReads, 2, reason: label);
      expect(find.text(expected), findsOneWidget, reason: label);
      if (label == 'index unchanged') {
        expect(julyReads, 2, reason: label);
        expect(juneReads, 1, reason: label);
      } else if (label == 'sole empty bucket') {
        expect(find.text('Older'), findsNothing, reason: label);
        expect(
          find.textContaining('Browse older'),
          findsNothing,
          reason: label,
        );
      }
      await tester.pumpWidget(const SizedBox.shrink());
    }
  });

  testWidgets(
    'photos_library_screen_discovery_404_replacement_skips_only_rechecked_empty_months',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var julyReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets(
                indexReads == 1
                    ? ['2026-07', '2026-06', '2026-05']
                    : ['2026-06', '2026-05'],
              );
            },
            readMonth: (key) {
              if (key == '2026-07') {
                julyReads++;
                throw const StubeProblem(
                  type: 'urn:stube:problem:not-found',
                  title: 'Month missing',
                  status: 404,
                );
              }
              if (key == '2026-06') {
                juneReads++;
                return Future.value(month(const [], key));
              }
              mayReads++;
              return Future.value(month([mayId], key));
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);

      expect(indexReads, 3);
      expect(julyReads, 1);
      expect(juneReads, 2);
      expect(mayReads, 1);
      expect(find.text('Rendered 2026-05'), findsOneWidget);
      expect(find.text(mayId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_discovery_empty_retry_keeps_bounded_advance_intent',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var julyReads = 0;
      var juneReads = 0;
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              if (indexReads == 2) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:unavailable',
                  title: 'Index unavailable',
                  status: 503,
                );
              }
              return buckets(['2026-07', '2026-06']);
            },
            readMonth: (key) {
              if (key == '2026-07') {
                julyReads++;
                return Future.value(month(const [], key));
              }
              juneReads++;
              return Future.value(month([juneId], key));
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(find.text('Photos is unavailable'), findsOneWidget);

      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(indexReads, 3);
      expect(julyReads, 2);
      expect(juneReads, 1);
      expect(find.text('Rendered 2026-06'), findsOneWidget);
      expect(find.text(juneId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_discovery_retry_obeys_exhausted_empty_budget',
    (tester) => exhaustedTraversalRetryCase(
      tester,
      discovery: true,
      repopulateCandidate: false,
      tryFreshOlder: false,
    ),
  );

  testWidgets(
    'photos_library_screen_older_retry_obeys_exhausted_empty_budget_and_allows_fresh_action',
    (tester) => exhaustedTraversalRetryCase(
      tester,
      discovery: false,
      repopulateCandidate: false,
      tryFreshOlder: true,
    ),
  );

  testWidgets(
    'photos_library_screen_discovery_retry_keeps_repopulated_exhausted_month',
    (tester) => exhaustedTraversalRetryCase(
      tester,
      discovery: true,
      repopulateCandidate: true,
      tryFreshOlder: false,
    ),
  );

  testWidgets(
    'photos_library_screen_older_retry_keeps_repopulated_exhausted_month',
    (tester) => exhaustedTraversalRetryCase(
      tester,
      discovery: false,
      repopulateCandidate: true,
      tryFreshOlder: false,
    ),
  );

  testWidgets(
    'photos_library_screen_exhausted_empty_retry_renders_after_body_settles',
    (tester) async {
      final activeSession = await session(tester);
      final heldApril = Completer<PhotosTimelineBucketContents>();
      final reads = <String, int>{};
      var indexReads = 0;
      const marchId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4da';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets([
                '2026-07',
                '2026-06',
                '2026-05',
                '2026-04',
                '2026-03',
              ]);
            },
            readMonth: (key) {
              final count = reads.update(
                key,
                (value) => value + 1,
                ifAbsent: () => 1,
              );
              switch (key) {
                case '2026-07':
                case '2026-06':
                case '2026-05':
                  return Future.value(month(const [], key));
                case '2026-04':
                  if (count == 1) {
                    throw const StubeProblem(
                      type: 'urn:stube:problem:unavailable',
                      title: 'Month unavailable',
                      status: 503,
                    );
                  }
                  return heldApril.future;
                default:
                  return Future.value(month([marchId], key));
              }
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(reads['2026-04'], 1);
      expect(find.text('Retry'), findsOneWidget);

      await tester.tap(find.text('Retry'));
      await tester.pump();
      expect(find.text('Loading your library'), findsOneWidget);
      expect(reads['2026-04'], 2);

      heldApril.complete(month(const [], '2026-04'));
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(reads['2026-04'], 2);
      expect(find.text('No photos in this month'), findsOneWidget);
      expect(find.text('Older'), findsOneWidget);

      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(reads['2026-03'], 1);
      expect(find.text('Rendered 2026-03'), findsOneWidget);
      expect(find.text(marchId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_exhausted_empty_first_read_renders_after_body_settles',
    (tester) =>
        exhaustedFirstReadCase(tester, discovery: true, olderAvailable: true),
  );

  testWidgets(
    'photos_library_screen_manual_exhausted_empty_first_read_renders_after_body_settles',
    (tester) =>
        exhaustedFirstReadCase(tester, discovery: false, olderAvailable: true),
  );

  testWidgets(
    'photos_library_screen_exhausted_empty_last_month_renders_without_older',
    (tester) =>
        exhaustedFirstReadCase(tester, discovery: true, olderAvailable: false),
  );

  testWidgets(
    'photos_library_screen_duplicate_retry_uses_the_rendered_month_intent',
    (tester) async {
      final activeSession = await session(tester);
      final heldApril = Completer<PhotosTimelineBucketContents>();
      final reads = <String, int>{};
      var indexReads = 0;
      const aprilId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4dc';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets([
                '2026-07',
                '2026-06',
                '2026-05',
                '2026-04',
                '2026-03',
              ]);
            },
            readMonth: (key) {
              final count = reads.update(
                key,
                (value) => value + 1,
                ifAbsent: () => 1,
              );
              switch (key) {
                case '2026-07':
                case '2026-06':
                case '2026-05':
                  return Future.value(month(const [], key));
                case '2026-04':
                  if (count == 1) {
                    throw const StubeProblem(
                      type: 'urn:stube:problem:unavailable',
                      title: 'Month unavailable',
                      status: 503,
                    );
                  }
                  if (count == 2) return heldApril.future;
                  return Future.value(month([aprilId], key));
                default:
                  return Future.value(month(const [], key));
              }
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(reads['2026-04'], 1);

      final retry = tester
          .widget<PhotosLibraryStatusView>(find.byType(PhotosLibraryStatusView))
          .onRetry!;
      retry();
      retry();
      await tester.pump();
      expect(find.text('Loading your library'), findsOneWidget);
      expect(indexReads, 4);
      expect(reads['2026-04'], 2);

      heldApril.complete(month([aprilId], '2026-04'));
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(reads['2026-04'], 2);
      expect(find.text('Rendered 2026-04'), findsOneWidget);
      expect(find.text(aprilId), findsOneWidget);

      final refresh = tester
          .widget<RefreshIndicator>(find.byType(RefreshIndicator))
          .onRefresh;
      final refreshFuture = refresh();
      await pumpUpdates(tester);
      await refreshFuture;
      expect(indexReads, 5);
      expect(find.text('Rendered 2026-04'), findsOneWidget);
      expect(find.text(aprilId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_saved_retry_callback_after_unmount_is_ignored',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var julyReads = 0;
      var juneReads = 0;
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      final now = DateTime.utc(2026, 12, 15, 12);
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            now: () => now,
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07', '2026-06']);
            },
            readMonth: (key) {
              if (key == '2026-07') {
                julyReads++;
                return Future.value(month([julyId], key));
              }
              juneReads++;
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Month cooldown',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(find.text('Retry in 30 s'), findsOneWidget);
      expect(indexReads, 1);
      expect(julyReads, 1);
      expect(juneReads, 1);
      final savedRetry = tester
          .widget<PhotosLibraryStatusView>(find.byType(PhotosLibraryStatusView))
          .onRetry!;

      await tester.pumpWidget(const MaterialApp(home: SizedBox.shrink()));
      savedRetry();
      expect(indexReads, 1);
      expect(julyReads, 1);
      expect(juneReads, 1);
      // Widget-test teardown also fails if the saved callback leaves a timer.
    },
  );

  testWidgets(
    'photos_library_screen_discovery_retry_drops_visited_months_when_june_disappears',
    (tester) => retryAfterRemovedJuneCase(tester, changeGeneration: false),
  );

  testWidgets(
    'photos_library_screen_discovery_generation_change_drops_visited_months_before_retry',
    (tester) => retryAfterRemovedJuneCase(tester, changeGeneration: true),
  );

  testWidgets(
    'photos_library_screen_older_generation_change_cannot_rebind_404_retry',
    (tester) async {
      final activeSession = await session(tester);
      var refreshGeneration = 1;
      var indexReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            refreshGeneration: () => refreshGeneration,
            readBuckets: () async {
              indexReads++;
              if (indexReads == 2) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:unavailable',
                  title: 'Index unavailable',
                  status: 503,
                );
              }
              return buckets(['2026-07', '2026-06', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') return Future.value(month([julyId], key));
              if (key == '2026-06') {
                juneReads++;
                if (juneReads == 2) {
                  throw const StubeProblem(
                    type: 'urn:stube:problem:not-found',
                    title: 'Month missing',
                    status: 404,
                  );
                }
                return Future.value(month(const [], key));
              }
              mayReads++;
              return Future.value(month(const [], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      callbacks.last();
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);

      refreshGeneration++;
      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(juneReads, 3);
      expect(mayReads, 0);
      expect(find.text('No photos in this month'), findsOneWidget);
      expect(find.text('Rendered 2026-05'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_external_refresh_retires_stale_empty_traversal',
    (tester) async {
      final activeSession = await session(tester);
      var refreshGeneration = 1;
      var indexReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            refreshGeneration: () => refreshGeneration,
            readBuckets: () async {
              indexReads++;
              if (indexReads == 2) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:unavailable',
                  title: 'Index unavailable',
                  status: 503,
                );
              }
              return buckets(['2026-07', '2026-06', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') return Future.value(month([julyId], key));
              if (key == '2026-06') {
                juneReads++;
                if (juneReads == 2) {
                  throw const StubeProblem(
                    type: 'urn:stube:problem:unavailable',
                    title: 'Month unavailable',
                    status: 503,
                  );
                }
                return Future.value(month(const [], key));
              }
              mayReads++;
              return Future.value(month(const [], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      callbacks.last();
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(find.text('Photos is unavailable'), findsOneWidget);

      refreshGeneration++;
      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(indexReads, 3);
      expect(juneReads, 2);
      expect(find.text('Retry'), findsOneWidget);

      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(juneReads, 3);
      expect(mayReads, 0);
      expect(find.text('No photos in this month'), findsOneWidget);
      expect(find.text('Rendered 2026-05'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_older_recheck_404_recovers_empty_candidate_then_advances',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07', '2026-06', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') return Future.value(month([julyId], key));
              if (key == '2026-06') {
                juneReads++;
                if (juneReads == 2) {
                  throw const StubeProblem(
                    type: 'urn:stube:problem:not-found',
                    title: 'Month missing',
                    status: 404,
                  );
                }
                return Future.value(month(const [], key));
              }
              mayReads++;
              return Future.value(month([mayId], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      callbacks.last();
      await pumpUpdates(tester);

      expect(indexReads, 4);
      expect(juneReads, 4);
      expect(mayReads, 1);
      expect(find.text('Retry'), findsNothing);
      expect(find.text('Rendered 2026-05'), findsOneWidget);
      expect(find.text(mayId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_older_retry_resumes_after_index_unavailable',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              if (indexReads == 2) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:unavailable',
                  title: 'Index unavailable',
                  status: 503,
                );
              }
              return buckets(['2026-07', '2026-06', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') return Future.value(month([julyId], key));
              if (key == '2026-06') {
                juneReads++;
                return Future.value(month(const [], key));
              }
              mayReads++;
              return Future.value(month([mayId], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      callbacks.last();
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(find.text('Photos is unavailable'), findsOneWidget);

      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(indexReads, 3);
      expect(juneReads, 2);
      expect(mayReads, 1);
      expect(find.text('Rendered 2026-05'), findsOneWidget);
      expect(find.text(mayId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_older_retry_after_recheck_body_failure_stays_or_advances',
    (tester) async {
      await retryAfterOlderRecheckFailure(tester, repopulateJuneOnRetry: false);
    },
  );

  testWidgets(
    'photos_library_screen_older_retry_keeps_repopulated_recheck_month',
    (tester) async {
      await retryAfterOlderRecheckFailure(tester, repopulateJuneOnRetry: true);
    },
  );

  testWidgets(
    'photos_library_screen_duplicate_older_callbacks_share_one_held_candidate',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      final juneRead = Completer<PhotosTimelineBucketContents>();
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07', '2026-06', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') return Future.value(month([julyId], key));
              if (key == '2026-06') {
                juneReads++;
                return juneReads == 1
                    ? juneRead.future
                    : Future.value(month(const [], key));
              }
              mayReads++;
              return Future.value(month([mayId], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      final older = callbacks.last;
      older();
      older();
      await tester.pump();
      expect(juneReads, 1);

      juneRead.complete(month(const [], '2026-06'));
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 2);
      expect(mayReads, 1);
      expect(find.text('Rendered 2026-05'), findsOneWidget);
      expect(find.text(mayId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_older_retry_of_empty_may_advances_with_same_budget',
    (tester) =>
        retryAfterOlderCandidateFailure(tester, repopulateMayOnRetry: false),
  );

  testWidgets(
    'photos_library_screen_older_retry_keeps_repopulated_may_candidate',
    (tester) =>
        retryAfterOlderCandidateFailure(tester, repopulateMayOnRetry: true),
  );

  testWidgets(
    'photos_library_screen_unauthenticated_older_recheck_clears_continuation',
    (tester) async {
      final activeSession = await session(tester);
      const accountIsActive = true;
      var indexReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            isSessionActive: (_) => accountIsActive,
            readBuckets: () async {
              indexReads++;
              if (indexReads == 2) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:unauthenticated',
                  title: 'Sign in required',
                  status: 401,
                );
              }
              return buckets(['2026-07', '2026-06', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') return Future.value(month([julyId], key));
              if (key == '2026-06') {
                juneReads++;
                return Future.value(month(const [], key));
              }
              mayReads++;
              return Future.value(month(const [], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      final staleOlder = callbacks.last;
      expect(find.text(julyId), findsOneWidget);
      staleOlder();
      await pumpUpdates(tester);
      expect(accountIsActive, isTrue);
      expect(find.text('Sign in again to view your library.'), findsOneWidget);
      expect(find.text(julyId), findsNothing);
      expect(mayReads, 0);

      staleOlder();
      await pumpUpdates(tester);
      expect(accountIsActive, isTrue);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(mayReads, 0);
    },
  );

  testWidgets(
    'photos_library_screen_discovery_and_fresh_older_each_get_own_empty_month_budget',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var julyReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      var aprilReads = 0;
      var marchReads = 0;
      var februaryReads = 0;
      var januaryReads = 0;
      final callbacks = <VoidCallback>[];
      const aprilId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d8';
      const januaryId =
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d9';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets([
                '2026-07',
                '2026-06',
                '2026-05',
                '2026-04',
                '2026-03',
                '2026-02',
                '2026-01',
              ]);
            },
            readMonth: (key) {
              switch (key) {
                case '2026-07':
                  julyReads++;
                  return Future.value(month(const [], key));
                case '2026-06':
                  juneReads++;
                  return Future.value(month(const [], key));
                case '2026-05':
                  mayReads++;
                  return Future.value(month(const [], key));
                case '2026-04':
                  aprilReads++;
                  return Future.value(month([aprilId], key));
                case '2026-03':
                  marchReads++;
                  return Future.value(month(const [], key));
                case '2026-02':
                  februaryReads++;
                  return Future.value(month(const [], key));
                default:
                  januaryReads++;
                  return Future.value(month([januaryId], key));
              }
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(julyReads, 2);
      expect(juneReads, 2);
      expect(mayReads, 2);
      expect(aprilReads, 1);
      expect(find.text('Rendered 2026-04'), findsOneWidget);
      expect(find.text(aprilId), findsOneWidget);

      callbacks.last();
      await pumpUpdates(tester);
      expect(indexReads, 6);
      expect(marchReads, 2);
      expect(februaryReads, 2);
      expect(januaryReads, 1);
      expect(find.text('Rendered 2026-01'), findsOneWidget);
      expect(find.text(januaryId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_empty_recheck_falls_back_when_month_is_removed',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var julyReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            now: () => DateTime.utc(2026, 12, 15, 12),
            readBuckets: () async {
              indexReads++;
              return buckets(
                indexReads == 1
                    ? ['2026-07', '2026-06', '2026-05']
                    : ['2026-07', '2026-05'],
              );
            },
            readMonth: (key) {
              switch (key) {
                case '2026-07':
                  julyReads++;
                  return Future.value(month([julyId], key));
                case '2026-06':
                  juneReads++;
                  if (juneReads == 1) {
                    throw const StubeProblem(
                      type: 'urn:stube:problem:rate-limited',
                      title: 'Month cooldown',
                      status: 429,
                      retryAfter: Duration(seconds: 30),
                    );
                  }
                  return Future.value(month(const [], key));
                default:
                  mayReads++;
                  return Future.value(month([mayId], key));
              }
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      callbacks.last();
      await pumpUpdates(tester);
      expect(find.text('Retry in 30 s'), findsOneWidget);

      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            now: () => DateTime.utc(2026, 12, 15, 12, 0, 31),
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') {
                julyReads++;
                return Future.value(month([julyId], key));
              }
              if (key == '2026-06') {
                juneReads++;
                return Future.value(month(const [], key));
              }
              mayReads++;
              return Future.value(month([mayId], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                ],
              );
            },
          ),
        ),
      );
      callbacks.last();
      await pumpUpdates(tester);

      expect(indexReads, 2);
      expect(juneReads, 2);
      expect(julyReads, 2);
      expect(mayReads, 0);
      expect(find.text('Rendered 2026-07'), findsOneWidget);
      expect(find.text(julyId), findsOneWidget);
    },
  );

  testWidgets('photos_library_screen_missing_month_revalidation_is_bounded', (
    tester,
  ) async {
    final activeSession = await session(tester);
    for (final removed in [false, true]) {
      var indexReads = 0;
      var juneReads = 0;
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets(
                indexReads == 1 || !removed
                    ? ['2026-07', '2026-06']
                    : ['2026-07', '2026-05'],
              );
            },
            readMonth: (key) {
              if (key == '2026-07') {
                return Future.value(month([julyId], key));
              }
              juneReads++;
              throw const StubeProblem(
                type: 'urn:stube:problem:not-found',
                title: 'Month missing',
                status: 404,
              );
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);

      expect(indexReads, 2, reason: 'removed=$removed');
      expect(juneReads, removed ? 1 : 2, reason: 'removed=$removed');
      if (removed) {
        expect(find.text('Rendered 2026-07'), findsOneWidget);
        expect(find.text('Photos is unavailable'), findsNothing);
      } else {
        expect(find.text('Month no longer available'), findsOneWidget);
      }
      await tester.pumpWidget(const SizedBox.shrink());
    }
  });

  testWidgets(
    'photos_library_screen_missing_month_retry_survives_index_unavailability',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var juneReads = 0;
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              if (indexReads == 2) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:unavailable',
                  title: 'Index unavailable',
                  status: 503,
                );
              }
              return buckets(['2026-07', '2026-06']);
            },
            readMonth: (key) {
              if (key == '2026-07') {
                return Future.value(month([julyId], key));
              }
              juneReads++;
              if (juneReads == 1) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:not-found',
                  title: 'Month missing',
                  status: 404,
                );
              }
              return Future.value(month([juneId], key));
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(find.text('Photos is unavailable'), findsOneWidget);

      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(
        indexReads,
        3,
        reason: 'one initial, one failed refresh and one retry',
      );
      expect(juneReads, 2);
      expect(find.text('Photos is unavailable'), findsNothing);
      expect(find.text(juneId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_index_continuation_is_discarded_on_session_replace',
    (tester) async {
      final oldSession = await session(tester);
      final newSession = await session(tester);
      var indexReads = 0;
      var juneReads = 0;
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      Widget view(AccountSession activeSession) => app(
        screen(
          session: activeSession,
          readBuckets: () async {
            indexReads++;
            if (indexReads == 2) {
              throw const StubeProblem(
                type: 'urn:stube:problem:unavailable',
                title: 'Index unavailable',
                status: 503,
              );
            }
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            juneReads++;
            throw const StubeProblem(
              type: 'urn:stube:problem:not-found',
              title: 'Month missing',
              status: 404,
            );
          },
          renderMonth: (_, key, items, loadOlder) => ListView(
            physics: const AlwaysScrollableScrollPhysics(),
            children: [
              Text('Rendered $key'),
              for (final item in items) Text(item.id),
              TextButton(onPressed: loadOlder, child: const Text('Older')),
            ],
          ),
        ),
      );

      await tester.pumpWidget(view(oldSession));
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(find.text('Photos is unavailable'), findsOneWidget);

      await tester.pumpWidget(view(newSession));
      await pumpUpdates(tester);
      expect(indexReads, 3);
      expect(juneReads, 1);
      expect(find.text('Rendered 2026-07'), findsOneWidget);
      expect(find.text('Photos is unavailable'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_navigation_return_discards_settled_index_retry',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var juneReads = 0;
      var refreshRequest = 0;
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      Widget view() => app(
        screen(
          session: activeSession,
          refreshRequest: refreshRequest,
          readBuckets: () async {
            indexReads++;
            if (indexReads == 2) {
              throw const StubeProblem(
                type: 'urn:stube:problem:unavailable',
                title: 'Index unavailable',
                status: 503,
              );
            }
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            juneReads++;
            throw const StubeProblem(
              type: 'urn:stube:problem:not-found',
              title: 'Month missing',
              status: 404,
            );
          },
          renderMonth: (_, key, items, loadOlder) => ListView(
            physics: const AlwaysScrollableScrollPhysics(),
            children: [
              Text('Rendered $key'),
              for (final item in items) Text(item.id),
              TextButton(onPressed: loadOlder, child: const Text('Older')),
            ],
          ),
        ),
      );

      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(find.text('Photos is unavailable'), findsOneWidget);

      refreshRequest++;
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      expect(indexReads, 3);
      expect(juneReads, 1);
      expect(find.text('Rendered 2026-07'), findsOneWidget);
      expect(find.text('Photos is unavailable'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_navigation_refresh_discards_deferred_older_during_and_after_cooldown',
    (tester) async {
      final activeSession = await session(tester);
      for (final refreshAfterDeadline in [false, true]) {
        var now = DateTime.utc(2026, 12, 15, 12);
        var refreshRequest = 0;
        var indexReads = 0;
        var julyReads = 0;
        var juneReads = 0;
        final callbacks = <VoidCallback>[];
        const julyId =
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
        const juneId =
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
        Widget view() => app(
          screen(
            session: activeSession,
            now: () => now,
            refreshRequest: refreshRequest,
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07', '2026-06']);
            },
            readMonth: (key) {
              if (key == '2026-07') {
                julyReads++;
                return Future.value(month([julyId], key));
              }
              juneReads++;
              if (juneReads == 1) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:rate-limited',
                  title: 'Month cooldown',
                  status: 429,
                  retryAfter: Duration(seconds: 30),
                );
              }
              return Future.value(month([juneId], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        );
        await tester.pumpWidget(view());
        await pumpUpdates(tester);
        callbacks.last();
        await pumpUpdates(tester);
        callbacks.last(); // Queue Older while June is rate limited.
        await pumpUpdates(tester);
        expect(indexReads, 1, reason: 'afterDeadline=$refreshAfterDeadline');
        expect(juneReads, 1, reason: 'afterDeadline=$refreshAfterDeadline');

        if (refreshAfterDeadline) {
          now = now.add(const Duration(seconds: 31));
        }
        refreshRequest++;
        await tester.pumpWidget(view());
        if (!refreshAfterDeadline) {
          expect(indexReads, 1, reason: 'during cooldown');
          now = now.add(const Duration(seconds: 31));
          await tester.pump(const Duration(seconds: 31));
        }
        await pumpUpdates(tester);

        expect(indexReads, 2, reason: 'afterDeadline=$refreshAfterDeadline');
        expect(julyReads, 2, reason: 'afterDeadline=$refreshAfterDeadline');
        expect(juneReads, 1, reason: 'afterDeadline=$refreshAfterDeadline');
        expect(find.text('Rendered 2026-07'), findsOneWidget);
        expect(find.text(julyId), findsOneWidget);
        expect(find.text(juneId), findsNothing);
        await tester.pumpWidget(const SizedBox.shrink());
      }
    },
  );

  testWidgets(
    'photos_library_screen_retry_continuation_drops_when_refresh_context_changes',
    (tester) async {
      final activeSession = await session(tester);
      final heldRetryIndex = Completer<PhotosTimelineBucketList>();
      var refreshGeneration = 1;
      var indexReads = 0;
      var julyReads = 0;
      var juneReads = 0;
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            refreshGeneration: () => refreshGeneration,
            readBuckets: () {
              indexReads++;
              if (indexReads == 2) {
                return Future.error(
                  const StubeProblem(
                    type: 'urn:stube:problem:unavailable',
                    title: 'Index unavailable',
                    status: 503,
                  ),
                );
              }
              if (indexReads == 3) return heldRetryIndex.future;
              return Future.value(buckets(['2026-07', '2026-06']));
            },
            readMonth: (key) {
              if (key == '2026-07') {
                julyReads++;
                return Future.value(month([julyId], key));
              }
              juneReads++;
              throw const StubeProblem(
                type: 'urn:stube:problem:not-found',
                title: 'Month missing',
                status: 404,
              );
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(find.text('Photos is unavailable'), findsOneWidget);

      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(indexReads, 3);
      expect(juneReads, 1);
      refreshGeneration++;
      heldRetryIndex.complete(buckets(['2026-07', '2026-06']));
      await pumpUpdates(tester);

      expect(indexReads, 4);
      expect(juneReads, 1);
      expect(julyReads, 2);
      expect(find.text('Rendered 2026-07'), findsOneWidget);
      expect(find.text('Photos is unavailable'), findsNothing);
    },
  );

  testWidgets('photos_library_screen_refresh_waiter_settles_on_session_loss', (
    tester,
  ) async {
    final activeSession = await session(tester);
    final index = Completer<PhotosTimelineBucketList>();
    var active = true;
    var refreshSettled = false;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          isSessionActive: (_) => active,
          readBuckets: () => index.future,
          readMonth: (key) async => month(const [], key),
          renderMonth: (_, _, _, _) => const SizedBox.shrink(),
        ),
      ),
    );
    await tester.pump();
    final refresh = tester
        .widget<RefreshIndicator>(find.byType(RefreshIndicator))
        .onRefresh();
    unawaited(refresh.then((_) => refreshSettled = true));
    active = false;
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await pumpUpdates(tester);
    expect(refreshSettled, isTrue);

    index.complete(buckets(['2026-07']));
    await pumpUpdates(tester);
    expect(find.text('No photos in this month'), findsNothing);
  });

  testWidgets('photos_library_screen_pull_refresh_retries_after_deadline', (
    tester,
  ) async {
    final activeSession = await session(tester);
    var now = DateTime.utc(2026, 12, 15, 12);
    var indexReads = 0;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          now: () => now,
          readBuckets: () async {
            indexReads++;
            if (indexReads == 1) {
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Slow down',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            }
            return buckets(const []);
          },
          readMonth: (key) async => month(const [], key),
          renderMonth: (_, _, _, _) => const SizedBox.shrink(),
        ),
      ),
    );
    await pumpUpdates(tester);
    final scroll = find.byType(CustomScrollView);
    final pullStart = tester.getTopLeft(scroll) + const Offset(12, 12);
    now = now.add(const Duration(seconds: 31));
    await tester.dragFrom(pullStart, const Offset(0, 400));
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await pumpUpdates(tester);
    await pumpUpdates(tester);
    expect(indexReads, 2);
    expect(find.text('No photos yet'), findsOneWidget);
  });

  testWidgets(
    'photos_library_screen_older_month_rate_limit_retries_same_month_after_deadline',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var julyReads = 0;
      var juneReads = 0;
      final juneRetry = Completer<PhotosTimelineBucketContents>();
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            now: () => now,
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07', '2026-06']);
            },
            readMonth: (key) {
              if (key == '2026-07') {
                julyReads++;
                return Future.value(month([julyId], key));
              }
              juneReads++;
              if (juneReads == 1) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:rate-limited',
                  title: 'Slow down',
                  status: 429,
                  retryAfter: Duration(seconds: 30),
                );
              }
              return juneRetry.future;
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(julyReads, 1);
      expect(juneReads, 1);
      expect(find.text(julyId), findsOneWidget);
      expect(find.text('Retry in 30 s'), findsOneWidget);

      now = now.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 31));
      await pumpUpdates(tester);
      expect(indexReads, 1);
      expect(juneReads, 1);
      expect(find.text('Retry'), findsOneWidget);
      await tester.tap(find.text('Retry'));
      await tester.pump();
      expect(juneReads, 2);
      expect(find.text(julyId), findsOneWidget);

      juneRetry.complete(month([juneId], '2026-06'));
      await pumpUpdates(tester);
      expect(juneReads, 2);
      expect(find.text(julyId), findsNothing);
      expect(find.text(juneId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_retry_revalidates_before_retrying_retained_month',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var juneReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      Widget view() => app(
        screen(
          session: activeSession,
          now: () => now,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            juneReads++;
            if (juneReads == 1) {
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Month cooldown',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            }
            return Future.value(month([juneId], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      );
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      final savedOlder = callbacks.last;
      savedOlder();
      await pumpUpdates(tester);
      expect(indexReads, 1);
      expect(juneReads, 1);

      savedOlder();
      await pumpUpdates(tester);
      now = now.add(const Duration(seconds: 31));
      await tester.pumpWidget(view());
      await tester.pump(const Duration(seconds: 1));
      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 2);
      expect(find.text(juneId), findsOneWidget);
      expect(find.text('Retry'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_incoming_refresh_joins_deferred_month_retry',
    (tester) async {
      final activeSession = await session(tester);
      final initialNow = DateTime.utc(2026, 12, 15, 12);
      var now = initialNow;
      var indexReads = 0;
      var juneReads = 0;
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            now: () => now,
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07', '2026-06']);
            },
            readMonth: (key) {
              if (key == '2026-07') {
                return Future.value(month([julyId], key));
              }
              juneReads++;
              if (juneReads == 1) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:rate-limited',
                  title: 'Month cooldown',
                  status: 429,
                  retryAfter: Duration(seconds: 30),
                );
              }
              return Future.value(month([juneId], key));
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(find.text('Retry in 30 s'), findsOneWidget);

      now = initialNow.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 1));
      expect(find.text('Retry'), findsOneWidget);
      now = initialNow.add(const Duration(seconds: 29));
      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(indexReads, 1);
      expect(juneReads, 1);

      now = initialNow.add(const Duration(seconds: 31));
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 2);
      expect(find.text(juneId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_retry_claims_deferred_refresh_before_timer',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var juneReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      Widget view() => app(
        screen(
          session: activeSession,
          now: () => now,
          readBuckets: () async {
            indexReads++;
            if (indexReads == 1) return buckets(['2026-07', '2026-06']);
            if (indexReads == 2) return buckets(['2026-07']);
            if (indexReads == 3) {
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Index cooldown',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            }
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            juneReads++;
            if (juneReads == 1) {
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Month cooldown',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            }
            return Future.value(month(const [], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      );
      await tester.pumpWidget(view());
      await pumpUpdates(tester);

      final savedOlder = callbacks.last;
      savedOlder();
      await pumpUpdates(tester);
      expect(juneReads, 1);
      expect(find.text('Retry in 30 s'), findsOneWidget);

      // Queue index revalidation and the source month, but leave the fake
      // timer pending while wall-clock time reaches its deadline.
      savedOlder();
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await pumpUpdates(tester);
      expect(indexReads, 1);
      expect(juneReads, 1);
      now = now.add(const Duration(seconds: 31));
      await tester.pumpWidget(view());
      await tester.pump(const Duration(seconds: 1));
      expect(find.text('Retry'), findsOneWidget);
      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(find.text('Rendered 2026-07'), findsOneWidget);

      // A later cooldown gets only its own index intent; the consumed older
      // target cannot trigger June when the index is restored.
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await pumpUpdates(tester);
      expect(indexReads, 3);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await pumpUpdates(tester);
      now = now.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 31));
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(juneReads, 1);
      expect(find.text(julyId), findsOneWidget);
    },
  );

  Future<void> olderSuccessAfterCooldown(
    WidgetTester tester, {
    required bool useSavedCallback,
  }) async {
    final activeSession = await session(tester);
    var now = DateTime.utc(2026, 12, 15, 12);
    var indexReads = 0;
    var juneReads = 0;
    final callbacks = <VoidCallback>[];
    const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
    const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
    Widget view() => app(
      screen(
        session: activeSession,
        now: () => now,
        readBuckets: () async {
          indexReads++;
          return buckets(['2026-07', '2026-06']);
        },
        readMonth: (key) {
          if (key == '2026-07') {
            return Future.value(month([julyId], key));
          }
          juneReads++;
          if (juneReads == 1) {
            throw const StubeProblem(
              type: 'urn:stube:problem:rate-limited',
              title: 'Month cooldown',
              status: 429,
              retryAfter: Duration(seconds: 30),
            );
          }
          return Future.value(month([juneId], key));
        },
        renderMonth: (_, key, items, loadOlder) {
          callbacks.add(loadOlder);
          return ListView(
            physics: const AlwaysScrollableScrollPhysics(),
            children: [
              Text('Rendered $key'),
              for (final item in items) Text(item.id),
              TextButton(onPressed: loadOlder, child: const Text('Older')),
            ],
          );
        },
      ),
    );
    await tester.pumpWidget(view());
    await pumpUpdates(tester);
    final savedOlder = callbacks.last;
    savedOlder();
    await pumpUpdates(tester);
    expect(juneReads, 1);
    expect(find.text('Retry in 30 s'), findsOneWidget);

    now = now.add(const Duration(seconds: 31));
    await tester.pumpWidget(view());
    final older = useSavedCallback ? savedOlder : callbacks.last;
    older();
    await pumpUpdates(tester);
    expect(indexReads, 1);
    expect(juneReads, 2);
    expect(find.text(julyId), findsNothing);
    expect(find.text(juneId), findsOneWidget);
    expect(find.text('Retry'), findsNothing);
    expect(find.text('Retry in 30 s'), findsNothing);
  }

  testWidgets(
    'photos_library_screen_deferred_index_continuation_keeps_its_generation',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var refreshRequest = 0;
      var indexReads = 0;
      var juneReads = 0;
      final indexA = Completer<PhotosTimelineBucketList>();
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      Widget view() => app(
        screen(
          session: activeSession,
          now: () => now,
          refreshRequest: refreshRequest,
          readBuckets: () {
            indexReads++;
            if (indexReads == 1) {
              return Future.value(buckets(['2026-07', '2026-06']));
            }
            if (indexReads == 2) return indexA.future;
            return Future.value(buckets(['2026-07', '2026-06']));
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            juneReads++;
            if (juneReads == 1) {
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Month cooldown',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            }
            return Future.value(month([juneId], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      );
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      final savedOlder = callbacks.last;
      savedOlder();
      await pumpUpdates(tester);
      savedOlder();
      await pumpUpdates(tester);
      expect(indexReads, 1);
      expect(juneReads, 1);

      now = now.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 31));
      expect(indexReads, 2);

      refreshRequest++;
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      expect(indexReads, 3);
      indexA.complete(buckets(['2026-07', '2026-06']));
      await pumpUpdates(tester);
      expect(indexReads, 3);
      expect(juneReads, 1);
      expect(find.text('Rendered 2026-07'), findsOneWidget);
      expect(find.text(julyId), findsOneWidget);
      expect(find.text(juneId), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_incoming_older_joins_deferred_refresh_only',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var juneReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      Widget view() => app(
        screen(
          session: activeSession,
          now: () => now,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            juneReads++;
            if (juneReads == 1) {
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Month cooldown',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            }
            return Future.value(month([juneId], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      );
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      final savedOlder = callbacks.last;
      savedOlder();
      await pumpUpdates(tester);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await pumpUpdates(tester);
      expect(indexReads, 1);
      expect(juneReads, 1);

      now = now.add(const Duration(seconds: 31));
      await tester.pumpWidget(view());
      await tester.pump(const Duration(seconds: 1));
      callbacks.last();
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 2);
      expect(find.text(juneId), findsOneWidget);
      expect(find.text('Retry'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_saved_older_success_clears_expired_retry_status',
    (tester) => olderSuccessAfterCooldown(tester, useSavedCallback: true),
  );

  testWidgets(
    'photos_library_screen_live_older_success_clears_expired_retry_status',
    (tester) => olderSuccessAfterCooldown(tester, useSavedCallback: false),
  );

  testWidgets(
    'photos_library_screen_empty_retried_older_month_revalidates_to_may',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
      Widget view() => app(
        screen(
          session: activeSession,
          now: () => now,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06', '2026-05']);
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            if (key == '2026-06') {
              juneReads++;
              if (juneReads == 1) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:rate-limited',
                  title: 'Month cooldown',
                  status: 429,
                  retryAfter: Duration(seconds: 30),
                );
              }
              return Future.value(month(const [], key));
            }
            mayReads++;
            return Future.value(month([mayId], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      );
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      final savedOlder = callbacks.last;
      savedOlder();
      await pumpUpdates(tester);
      expect(find.text('Retry in 30 s'), findsOneWidget);

      now = now.add(const Duration(seconds: 31));
      await tester.pumpWidget(view());
      savedOlder();
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 3);
      expect(mayReads, 1);
      expect(find.text('Rendered 2026-05'), findsOneWidget);
      expect(find.text(mayId), findsOneWidget);
      expect(find.text('Retry'), findsNothing);
      expect(find.text('Retry in 30 s'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_empty_retried_older_month_stays_when_recheck_populates_it',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            now: () => now,
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07', '2026-06', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') {
                return Future.value(month([julyId], key));
              }
              if (key == '2026-06') {
                juneReads++;
                if (juneReads == 1) {
                  throw const StubeProblem(
                    type: 'urn:stube:problem:rate-limited',
                    title: 'Month cooldown',
                    status: 429,
                    retryAfter: Duration(seconds: 30),
                  );
                }
                return Future.value(
                  month(juneReads == 2 ? const [] : [juneId], key),
                );
              }
              mayReads++;
              return Future.value(month([mayId], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      final older = callbacks.last;
      older();
      await pumpUpdates(tester);
      now = now.add(const Duration(seconds: 31));
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            now: () => now,
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07', '2026-06', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') return Future.value(month([julyId], key));
              if (key == '2026-06') {
                juneReads++;
                return Future.value(
                  month(juneReads == 2 ? const [] : [juneId], key),
                );
              }
              mayReads++;
              return Future.value(month([mayId], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      older();
      await pumpUpdates(tester);

      expect(indexReads, 2);
      expect(juneReads, 3);
      expect(mayReads, 0);
      expect(find.text('Rendered 2026-06'), findsOneWidget);
      expect(find.text(juneId), findsOneWidget);
      expect(find.text(mayId), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_pull_refresh_restores_selected_month_only_if_indexed',
    (tester) async {
      final activeSession = await session(tester);
      for (final keepJune in [true, false]) {
        var indexReads = 0;
        var juneReads = 0;
        var julyReads = 0;
        var mayReads = 0;
        const julyId =
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
        const juneId =
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
        const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
        await tester.pumpWidget(
          app(
            screen(
              session: activeSession,
              readBuckets: () async {
                indexReads++;
                return buckets(
                  indexReads == 1 || keepJune
                      ? ['2026-07', '2026-06', '2026-05']
                      : ['2026-07', '2026-05'],
                );
              },
              readMonth: (key) {
                if (key == '2026-07') {
                  julyReads++;
                  return Future.value(month([julyId], key));
                }
                if (key == '2026-06') {
                  juneReads++;
                  return Future.value(
                    month(juneReads == 1 ? [juneId] : const [], key),
                  );
                }
                mayReads++;
                return Future.value(month([mayId], key));
              },
              renderMonth: (_, key, items, loadOlder) => ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              ),
            ),
          ),
        );
        await pumpUpdates(tester);
        await tester.tap(find.text('Older'));
        await pumpUpdates(tester);
        expect(find.text('Rendered 2026-06'), findsOneWidget);

        final refresh = tester
            .widget<RefreshIndicator>(find.byType(RefreshIndicator))
            .onRefresh();
        await refresh;
        await pumpUpdates(tester);
        expect(indexReads, 2, reason: 'keepJune=$keepJune');
        if (keepJune) {
          expect(juneReads, 2);
          expect(find.text('No photos in this month'), findsOneWidget);
          expect(find.text('Older'), findsOneWidget);
          expect(find.text(julyId), findsNothing);
        } else {
          expect(juneReads, 1);
          expect(julyReads, 2);
          expect(mayReads, 0);
          expect(find.text('Rendered 2026-07'), findsOneWidget);
          expect(find.text(julyId), findsOneWidget);
          expect(find.text(juneId), findsNothing);
        }
        await tester.pumpWidget(const SizedBox.shrink());
      }
    },
  );

  testWidgets(
    'photos_library_screen_older_success_does_not_clear_newer_status',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var refreshRequest = 0;
      var indexReads = 0;
      var juneReads = 0;
      final juneResponse = Completer<PhotosTimelineBucketContents>();
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      Widget view() => app(
        screen(
          session: activeSession,
          now: () => now,
          refreshRequest: refreshRequest,
          readBuckets: () async {
            indexReads++;
            if (indexReads == 1) return buckets(['2026-07', '2026-06']);
            throw const StubeProblem(
              type: 'urn:stube:problem:unavailable',
              title: 'Newer index failure',
              status: 503,
            );
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            juneReads++;
            if (juneReads == 1) {
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Month cooldown',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            }
            return juneResponse.future;
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      );
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      callbacks.last();
      await pumpUpdates(tester);
      expect(find.text('Retry in 30 s'), findsOneWidget);

      now = now.add(const Duration(seconds: 31));
      await tester.pumpWidget(view());
      callbacks.last();
      await pumpUpdates(tester);
      expect(juneReads, 2);

      refreshRequest++;
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(find.text('Photos is unavailable'), findsOneWidget);

      juneResponse.complete(month([juneId], '2026-06'));
      await pumpUpdates(tester);
      expect(find.text('Photos is unavailable'), findsOneWidget);
      expect(find.text(juneId), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_cooldown_defers_older_navigation_to_fresh_index',
    (tester) async {
      final activeSession = await session(tester);
      final cases = <(String, List<String>, String?)>[
        ('same target', ['2026-07', '2026-06'], '2026-06'),
        ('replacement target', ['2026-07', '2026-05'], '2026-05'),
        ('target removed', ['2026-07'], null),
      ];
      for (final (label, refreshedKeys, expectedMonth) in cases) {
        var now = DateTime.utc(2026, 12, 15, 12);
        var indexReads = 0;
        var julyReads = 0;
        var juneReads = 0;
        var mayReads = 0;
        final callbacks = <VoidCallback>[];
        const julyId =
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
        const juneId =
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
        const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
        Widget view() => app(
          screen(
            session: activeSession,
            now: () => now,
            readBuckets: () async {
              indexReads++;
              return buckets(
                indexReads == 1
                    ? ['2026-07', '2026-06', '2026-05']
                    : refreshedKeys,
              );
            },
            readMonth: (key) {
              if (key == '2026-07') {
                julyReads++;
                return Future.value(month([julyId], key));
              }
              if (key == '2026-06') {
                juneReads++;
                if (juneReads == 1) {
                  throw const StubeProblem(
                    type: 'urn:stube:problem:rate-limited',
                    title: 'Slow down',
                    status: 429,
                    retryAfter: Duration(seconds: 30),
                  );
                }
                return Future.value(month([juneId], key));
              }
              mayReads++;
              return Future.value(month([mayId], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        );
        await tester.pumpWidget(view());
        await pumpUpdates(tester);
        final savedOlder = callbacks.last;
        savedOlder();
        await pumpUpdates(tester);
        expect(juneReads, 1, reason: label);
        expect(find.text(julyId), findsOneWidget, reason: label);
        expect(find.text('Retry in 30 s'), findsOneWidget, reason: label);

        callbacks.last();
        final refresh = tester
            .widget<RefreshIndicator>(find.byType(RefreshIndicator))
            .onRefresh();
        await tester.pump();
        expect(indexReads, 1, reason: label);
        expect(juneReads, 1, reason: label);

        now = now.add(const Duration(seconds: 31));
        await tester.pump(const Duration(seconds: 31));
        await pumpUpdates(tester);
        await refresh;
        expect(indexReads, 2, reason: label);
        expect(julyReads, 2, reason: label);
        switch (expectedMonth) {
          case '2026-06':
            expect(juneReads, 2, reason: label);
            expect(find.text(juneId), findsOneWidget, reason: label);
          case '2026-05':
            expect(juneReads, 1, reason: label);
            expect(mayReads, 1, reason: label);
            expect(find.text(mayId), findsOneWidget, reason: label);
          case null:
            expect(juneReads, 1, reason: label);
            expect(mayReads, 0, reason: label);
            expect(find.text(julyId), findsOneWidget, reason: label);
        }
        await tester.pumpWidget(const SizedBox.shrink());
      }
    },
  );

  testWidgets(
    'photos_library_screen_loaded_short_month_supports_pull_to_refresh',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      const assetId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07']);
            },
            readMonth: (key) async => month([assetId], key),
            renderMonth: (_, key, items, _) => ListView(
              // Short loaded months need this for RefreshIndicator overscroll.
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      expect(find.text(assetId), findsOneWidget);
      final scroll = find.byType(ListView);
      final start = tester.getTopLeft(scroll) + const Offset(12, 12);
      await tester.dragFrom(start, const Offset(0, 400));
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      await pumpUpdates(tester);
      expect(indexReads, 2);
    },
  );

  testWidgets('photos_library_screen_pull_refresh_waits_for_retry_after', (
    tester,
  ) async {
    final activeSession = await session(tester);
    final now = DateTime.utc(2026, 12, 15, 12);
    var indexReads = 0;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          now: () => now,
          readBuckets: () async {
            indexReads++;
            if (indexReads == 1) {
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Slow down',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            }
            return buckets(const []);
          },
          readMonth: (key) async => month(const [], key),
          renderMonth: (_, _, _, _) => const SizedBox.shrink(),
        ),
      ),
    );
    await pumpUpdates(tester);
    final scroll = find.byType(CustomScrollView);
    final pullStart = tester.getTopLeft(scroll) + const Offset(12, 12);
    await tester.dragFrom(pullStart, const Offset(0, 400));
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await pumpUpdates(tester);
    expect(indexReads, 1);
  });

  testWidgets(
    'photos_library_screen_maps_terminal_and_retryable_index_states',
    (tester) async {
      for (final (type, title, retry) in [
        ('urn:stube:problem:not-found', 'Photos is turned off', false),
        ('urn:stube:problem:forbidden', 'No access to Photos', false),
        (
          'urn:stube:problem:photos:library-too-large',
          'Library too large',
          false,
        ),
        ('urn:stube:problem:unavailable', 'Photos is unavailable', true),
      ]) {
        final activeSession = await session(tester);
        var reads = 0;
        await tester.pumpWidget(
          app(
            screen(
              session: activeSession,
              readBuckets: () async {
                reads++;
                if (retry && reads > 1) return buckets(const []);
                final status = switch (type) {
                  'urn:stube:problem:not-found' => 404,
                  'urn:stube:problem:forbidden' => 403,
                  'urn:stube:problem:photos:library-too-large' => 503,
                  _ => 503,
                };
                throw StubeProblem(
                  type: type,
                  title: 'Synthetic error',
                  status: status,
                );
              },
              readMonth: (key) async => month(const [], key),
              renderMonth: (_, _, _, _) => const SizedBox.shrink(),
            ),
          ),
        );
        await pumpUpdates(tester);

        expect(find.text(title), findsOneWidget, reason: type);
        expect(find.text('Retry'), retry ? findsOneWidget : findsNothing);
        if (retry) {
          await tester.tap(find.text('Retry'));
          await pumpUpdates(tester);
          expect(reads, 2);
          expect(find.text('No photos yet'), findsOneWidget);
        }
        await tester.pumpWidget(const SizedBox.shrink());
      }
    },
  );
}
