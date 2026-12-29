import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/search_tab.dart';
import 'support/vertical_scrollable.dart';

const _july = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
const _june = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
const _pixel =
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==';

http.Response _json(Object body, [int status = 200]) => http.Response(
  jsonEncode(body),
  status,
  headers: {
    'content-type': status == 200
        ? 'application/json'
        : 'application/problem+json',
  },
);

/// A real directory that runs [onList] before it lists its files.
class _ListedDirectory implements Directory {
  _ListedDirectory(this._real, this.onList);

  final Directory _real;
  final Future<void> Function() onList;

  @override
  String get path => _real.path;

  @override
  Future<bool> exists() => _real.exists();

  @override
  Stream<FileSystemEntity> list({
    bool recursive = false,
    bool followLinks = true,
  }) async* {
    await onList();
    yield* _real.list(recursive: recursive, followLinks: followLinks);
  }

  @override
  Future<FileSystemEntity> delete({bool recursive = false}) =>
      _real.delete(recursive: recursive);

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

/// The home server: reachable, out of reach, or answering the month index with [problem].
class _Home {
  var reachable = true;
  var silent = false;
  (String, int)? problem;

  /// Answers the month index with 401, which makes the client ask for a new token.
  var unauthorized = false;

  /// Holds back the answers to the month index until completed.
  Completer<void>? indexGate;
  var indexReads = 0;

  /// Answers one month with a problem.
  (String, int)? monthProblem;
  var months = {'2026-07': 'july-1', '2026-06': 'june-1'};
  final paths = <String>[];

  late final client = MockClient((request) async {
    if (!reachable) throw http.ClientException('Network is unreachable');
    if (silent) await Completer<void>().future;
    final path = request.url.path;
    paths.add(path);
    if (path == '/oauth/token') {
      return _json({
        'access_token': accessToken,
        'refresh_token': refreshToken,
        'expires_in': 3600,
      });
    }
    if (path == '/.well-known/stube') {
      return _json({
        'name': 'Home',
        'version': '0.1.0',
        'modules': const <Object?>[],
        'links': {
          'openid-configuration':
              '${request.url.origin}/.well-known/openid-configuration',
        },
        'search': {
          'source_types': ['photos/asset'],
        },
      });
    }
    if (path == '/api/photos/v1/timeline/buckets') {
      indexReads++;
      if (indexGate case final gate?) await gate.future;
      if (unauthorized) {
        return _json({
          'type': 'urn:stube:problem:unauthenticated',
          'title': 'No',
          'status': 401,
        }, 401);
      }
      if (problem case (final type, final status)) {
        return _json({
          'type': 'urn:stube:problem:$type',
          'title': 'No',
          'status': status,
        }, status);
      }
      return _json({
        'buckets': [
          for (final MapEntry(:key, value: etag) in months.entries)
            {'count': 1, 'etag': etag, 'key': key},
        ],
      });
    }
    if (path.startsWith('/api/photos/v1/timeline/buckets/')) {
      if (monthProblem case (final type, final status)) {
        return _json({
          'type': 'urn:stube:problem:$type',
          'title': 'No',
          'status': status,
        }, status);
      }
      final key = request.url.pathSegments.last;
      return _json({
        'items': [
          {
            'archived': false,
            'favourite': false,
            'has_motion': false,
            'id': switch (key) {
              '2026-07' => _july,
              '2026-06' => _june,
              _ =>
                '${_june.substring(0, _june.length - 4)}${key.substring(2, 4)}${key.substring(5)}',
            },
            'kind': 'photo',
            'taken_local': '$key-05T23:30:00',
            'thumb_v': 'v1',
          },
        ],
      });
    }
    if (path.contains('/thumbnail/')) {
      return http.Response.bytes(
        base64Decode(_pixel),
        200,
        headers: {'content-type': 'image/png'},
      );
    }
    return http.Response('{}', 404);
  });
}

void main() {
  group('the Photos app', () {
    late _Home home;
    late Phone phone;

    List<String> savedPhotos() => [
      for (final entry in phone.root.listSync(recursive: true))
        if (entry.path.contains('photos-library')) entry.path,
    ];

    Future<void> loaded(WidgetTester tester) async {
      await settle(
        tester,
        done: () => find.text('Loading your library').evaluate().isEmpty,
      );
      await elapse(tester);
    }

    Future<void> launch(
      WidgetTester tester, {
      Duration retryEvery = const Duration(seconds: 20),
    }) async {
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(
        StubeApp(
          httpClient: home.client,
          openStorage: phone.open,
          secrets: phone.secrets,
          createSessions: (_) => phone.sessions(tokenClient: home.client),
          bindingRetryEvery: retryEvery,
        ),
      );
      await settle(
        tester,
        done: () => find.byType(PhotosLibraryNavigation).evaluate().isNotEmpty,
      );
      await loaded(tester);
    }

    /// Enough months that the oldest ones are read only once scrolled to.
    final aYear = {
      for (var month = 12; month >= 1; month--)
        '2025-${month.toString().padLeft(2, '0')}': 'month-$month',
    };

    Future<void> toOldest(WidgetTester tester) async {
      final position = tester
          .state<ScrollableState>(verticalScrollable.first)
          .position;
      position.jumpTo(position.maxScrollExtent);
      await tester.pump();
    }

    Future<void> start(
      WidgetTester tester, {
      Map<String, String>? months,
    }) async {
      platform(TargetPlatform.android);
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      home = _Home();
      if (months != null) home.months = months;
      phone = await real(tester, Phone.create);
      addTearDown(phone.dispose);
      await real(tester, phone.seed);
      await launch(tester);
      expect(find.byType(StubeMediaTile), findsWidgets);
      expect(find.byType(StubeOfflineBanner), findsNothing);
      await settleOrFail(
        tester,
        done: () => savedPhotos().any((path) => path.contains('/t-')),
        what: 'the thumbnail to be saved',
      );
    }

    testWidgets('timeline_offline_shows_cached_thumbnails', (tester) async {
      await start(tester);
      home.reachable = false;
      await launch(tester);

      expect(find.byType(StubeOfflineBanner), findsOneWidget);
      final tile = tester.widget<StubeMediaTile>(
        find.byType(StubeMediaTile).first,
      );
      expect(tile.item.id, _july);
      expect(
        find.descendant(
          of: find.byType(StubeMediaTile),
          matching: find.byType(Image),
        ),
        findsWidgets,
      );
      expect(searchTab(), findsNothing);

      home.reachable = true;
      await tester.tap(find.text('Retry'));
      await settleOrFail(
        tester,
        done: () => find.byType(StubeOfflineBanner).evaluate().isEmpty,
        what: 'the banner to go',
      );
      expect(find.byType(StubeMediaTile), findsWidgets);
    });

    testWidgets(
      'the_library_looks_again_when_the_server_is_back_without_a_tap',
      (tester) async {
        await start(tester);
        home.reachable = false;
        await launch(tester, retryEvery: const Duration(milliseconds: 200));
        expect(find.byType(StubeOfflineBanner), findsOneWidget);
        List<String> shown() => [
          for (final tile in tester.widgetList<StubeMediaTile>(
            find.byType(StubeMediaTile),
          ))
            tile.item.id,
        ];
        final before = shown();
        expect(before, isNotEmpty);

        // The app asks for its token again by itself; nobody taps Retry or leaves the app.
        home.reachable = true;
        await settleOrFail(
          tester,
          done: () => find.byType(StubeOfflineBanner).evaluate().isEmpty,
          what: 'the banner to go once the server answers',
        );

        expect(
          shown(),
          before,
          reason: 'what the person looks at stays where it is',
        );
      },
    );

    testWidgets('search_goes_away_when_a_later_month_is_the_saved_copy', (
      tester,
    ) async {
      await start(tester, months: aYear);
      int saved() =>
          savedPhotos().where((path) => path.endsWith('month.json')).length;
      final newest = saved();
      await toOldest(tester);
      await settleOrFail(
        tester,
        done: () => saved() > newest,
        what: 'an older month to be saved',
      );
      await launch(tester);
      expect(searchTab(), findsOneWidget);

      home.reachable = false;
      await toOldest(tester);
      await settleOrFail(
        tester,
        done: () => find.byType(StubeOfflineBanner).evaluate().isNotEmpty,
        what: 'the saved copy of the older month',
      );
      expect(searchTab(), findsNothing);

      home.reachable = true;
      await tester.tap(find.text('Retry').first);
      await settleOrFail(
        tester,
        done: () => searchTab().evaluate().isNotEmpty,
        what: 'Search to come back',
      );
      expect(find.byType(StubeOfflineBanner), findsNothing);
    });

    testWidgets('offline_with_nothing_saved_says_so', (tester) async {
      await start(tester);
      home.reachable = false;
      final saved = Directory(savedPhotos().first);
      await real(tester, () => saved.delete(recursive: true));
      await launch(tester);

      expect(find.text("Can't reach your server"), findsOneWidget);
      expect(find.byType(StubeOfflineBanner), findsNothing);
    });

    testWidgets(
      'the_library_that_could_not_be_reached_and_has_nothing_saved_looks_again_when_the_server_is_back',
      (tester) async {
        await start(tester);
        home.reachable = false;
        final saved = Directory(savedPhotos().first);
        await real(tester, () => saved.delete(recursive: true));
        await launch(tester, retryEvery: const Duration(milliseconds: 200));
        expect(find.text("Can't reach your server"), findsOneWidget);

        home.reachable = true;
        await settleOrFail(
          tester,
          done: () => find.byType(StubeMediaTile).evaluate().isNotEmpty,
          what: 'the library to load once the server answers',
        );
        expect(find.text("Can't reach your server"), findsNothing);
      },
    );

    testWidgets('server_error_is_not_offline', (tester) async {
      await start(tester);
      home.problem = ('internal', 500);
      await launch(tester);

      expect(find.byType(StubeOfflineBanner), findsNothing);
      expect(find.byType(StubeMediaTile), findsNothing);
      expect(find.text('Something went wrong'), findsOneWidget);
    });

    testWidgets('a_sign_out_that_kept_the_account_keeps_saving', (
      tester,
    ) async {
      await start(tester, months: aYear);
      phone.secrets.failDeletes = true;
      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(ListTile, 'Sign out'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
      await settleOrFail(
        tester,
        done: () => find
            .textContaining('This account is still signed in')
            .evaluate()
            .isNotEmpty,
        what: 'the notice',
      );
      final before = savedPhotos().where((path) => path.contains('/m-')).length;
      await toOldest(tester);
      await settleOrFail(
        tester,
        done: () =>
            savedPhotos().where((path) => path.contains('/m-')).length > before,
        what: 'the older month to be saved',
      );
    });

    // Settings covers the Library, so only a finder that looks offstage too says it is gone.
    Future<void> signOut(WidgetTester tester) async {
      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(ListTile, 'Sign out'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
      await settleOrFail(
        tester,
        done: () => find
            .byType(PhotosLibraryNavigation, skipOffstage: false)
            .evaluate()
            .isEmpty,
        what: 'the sign-out',
      );
    }

    testWidgets('sign_out_deletes_the_saved_photos', (tester) async {
      await start(tester);

      await signOut(tester);

      expect(savedPhotos(), isEmpty);
    });

    testWidgets('a_read_answered_after_sign_out_saves_nothing', (tester) async {
      await start(tester);
      // Coming back to the Library reads the list again; its answer is held back.
      final gate = home.indexGate = Completer<void>();
      final before = home.indexReads;
      for (final destination in ['Albums', 'Library']) {
        await tester.tap(find.text(destination).last);
        await elapse(tester);
      }
      expect(
        home.indexReads,
        greaterThan(before),
        reason: 'a read is under way',
      );

      await signOut(tester);
      expect(savedPhotos(), isEmpty);

      gate.complete();
      await elapse(tester);
      await elapse(tester);

      expect(savedPhotos(), isEmpty);
    });
  });

  group('the saved Library', () {
    late _Home home;
    late Phone phone;
    late AccountSession session;
    late Directory cache;

    setUp(() async {
      home = _Home();
      phone = await Phone.create();
      session = (await phone.seed())!;
      cache = Directory('${phone.support.path}/cache');
    });
    tearDown(() => phone.dispose());

    SavedPhotosLibrary library({
      int limit = 1 << 30,
      bool Function()? isCurrent,
    }) => SavedPhotosLibrary(
      client: PhotosLibraryClient(
        session: session,
        httpClient: home.client,
        isCurrent: isCurrent ?? () => true,
        refreshGeneration: () => 0,
      ),
      session: session,
      isCurrent: isCurrent ?? () => true,
      directory: cache,
      maxThumbnailBytes: limit,
      patience: const Duration(milliseconds: 200),
    );

    Future<void> thumbnail(SavedPhotosLibrary library, String id) async {
      final transfer = ThumbnailTransfer();
      final stream = await library.getAssetThumbnail(
        assetId: id,
        thumbV: 'v1',
        transfer: transfer,
        canSendRequest: () => true,
      );
      expect(await stream.expand((chunk) => chunk).toList(), isNotEmpty);
      await transfer.released;
    }

    Future<void> browse(SavedPhotosLibrary library) async {
      final list = await library.listTimelineBuckets();
      for (final bucket in list.buckets) {
        final month = await library.getTimelineBucket(bucket.key);
        for (final item in month.items) {
          await thumbnail(library, item.id);
        }
      }
      await library.written;
    }

    test('needs_a_look_only_while_it_shows_what_the_server_could_not_give', () async {
      final saved = library();
      expect(saved.needsLook, isFalse);
      await browse(saved);
      expect(saved.needsLook, isFalse, reason: 'the server answered');

      home.reachable = false;
      await saved.listTimelineBuckets();
      expect(saved.needsLook, isTrue, reason: 'the saved copy is shown');

      home.reachable = true;
      await saved.listTimelineBuckets();
      expect(saved.needsLook, isFalse);

      home.problem = ('internal', 500);
      await expectLater(saved.listTimelineBuckets(), throwsA(isA<Object>()));
      expect(
        saved.needsLook,
        isFalse,
        reason:
            'the server answered, with a problem: looking again says the same',
      );
      await saved.written;
    });

    test(
      'needs_a_look_when_nothing_is_saved_and_the_server_cannot_be_reached',
      () async {
        home.reachable = false;
        final empty = library();

        await expectLater(empty.listTimelineBuckets(), throwsA(isA<Object>()));
        expect(empty.needsLook, isTrue);

        home.reachable = true;
        await empty.listTimelineBuckets();
        expect(empty.needsLook, isFalse);
        await empty.written;
      },
    );

    Future<List<String>> offlineMonths() async {
      home.reachable = false;
      final list = await library().listTimelineBuckets();
      return [for (final bucket in list.buckets) bucket.key];
    }

    test(
      'a_token_lock_that_cannot_be_taken_is_not_an_unreachable_server',
      () async {
        // A session whose token requests reach the test server.
        final adopted = await phone
            .sessions(tokenClient: home.client)
            .adopt(serverAt('https://home.example.org'), signedIn());
        final own = (adopted as SessionAdopted).session;
        final saved = SavedPhotosLibrary(
          client: PhotosLibraryClient(
            session: own,
            httpClient: home.client,
            isCurrent: () => true,
            refreshGeneration: () => 0,
          ),
          session: own,
          isCurrent: () => true,
          directory: cache,
          patience: const Duration(milliseconds: 200),
        );
        await browse(saved);
        // An earlier request got no answer: the manager still says so.
        home.reachable = false;
        expect(await own.tokens.refresh(), isNull);
        expect(own.tokens.serverUnreachable, isTrue);
        home.reachable = true;
        // The lock cannot be taken (a file where its folder should be).
        final locks = Directory('${phone.accounts.path}/locks');
        await locks.delete(recursive: true);
        await File(locks.path).writeAsString('');
        home.unauthorized = true;

        await expectLater(
          saved.listTimelineBuckets(),
          throwsA(
            isA<StubeProblem>().having(
              (e) => e.type,
              'type',
              sessionRefreshUnavailable.type,
            ),
          ),
        );

        expect(own.tokens.lastRefreshFailure, RefreshFailure.busy);
        expect(saved.offline.value, isFalse);
        // Not offline, but the failure is looked at again once a token can be had.
        expect(saved.needsLook, isTrue);

        await File(locks.path).delete();
        await locks.create();
        home.unauthorized = false;
        await saved.listTimelineBuckets();
        expect(saved.needsLook, isFalse);
        await saved.written;
      },
    );

    test('only_months_already_opened_are_listed_offline', () async {
      final online = library();
      await online.listTimelineBuckets();
      await online.getTimelineBucket('2026-06');
      await online.written;
      expect(await offlineMonths(), ['2026-06']);
    });

    test('a_silent_server_shows_the_saved_months', () async {
      await browse(library());
      home.silent = true;
      final waiting = library();
      final list = await waiting.listTimelineBuckets();
      expect(list.buckets, hasLength(2));
      expect(waiting.offline.value, isTrue);
    });

    test('nothing_saved_reports_the_connection_failure', () async {
      home.reachable = false;
      final empty = library();
      await expectLater(
        empty.listTimelineBuckets(),
        throwsA(isA<http.ClientException>()),
      );
      expect(empty.offline.value, isFalse);
    });

    test('a_saved_thumbnail_is_not_requested_again', () async {
      await browse(library());
      home.paths.clear();
      await browse(library());
      expect(home.paths.where((path) => path.contains('/thumbnail/')), isEmpty);
    });

    test('a_changed_or_missing_month_is_deleted_with_its_thumbnails', () async {
      await browse(library());
      home.months = {'2026-07': 'july-2'};
      final next = library();
      await next.listTimelineBuckets();
      await next.written;
      expect(
        cache.listSync(recursive: true).whereType<File>(),
        hasLength(1),
        reason: 'only the new index is left',
      );
      home.reachable = false;
      await expectLater(
        library().listTimelineBuckets(),
        throwsA(isA<http.ClientException>()),
      );
    });

    test('a_refusal_is_passed_on_and_shows_nothing_saved', () async {
      await browse(library());
      home.problem = ('forbidden', 403);
      final refused = library();
      await expectLater(
        refused.listTimelineBuckets(),
        throwsA(isA<StubeProblem>()),
      );
      expect(refused.offline.value, isFalse);
    });

    test('photos_turned_off_deletes_the_saved_months', () async {
      await browse(library());
      // The leftovers of an earlier sign-in go too.
      session = (await phone.seed())!;
      home.problem = ('not-found', 404);
      final off = library();
      await expectLater(
        off.listTimelineBuckets(),
        throwsA(isA<StubeProblem>()),
      );
      await off.written;
      expect(cache.listSync(recursive: true).whereType<File>(), isEmpty);
    });

    for (final (type, status, kept) in [
      ('not-found', 404, ['2026-06']),
      ('forbidden', 403, ['2026-07', '2026-06']),
    ]) {
      test('a_month_answered_with_${status}_keeps_$kept', () async {
        await browse(library());
        final online = library();
        await online.listTimelineBuckets();
        final july = await online.getTimelineBucket('2026-07');
        home.monthProblem = (type, status);
        await expectLater(
          online.getTimelineBucket('2026-07'),
          throwsA(isA<StubeProblem>()),
        );
        // A tile still on screen saves nothing for a month that is gone.
        await thumbnail(online, july.items.single.id);
        await online.written;
        final months = cache
            .listSync(recursive: true)
            .whereType<Directory>()
            .where((d) => d.path.contains('/m-'));
        expect(months, hasLength(kept.length));
        expect(await offlineMonths(), kept);
      });
    }

    test('oldest_months_go_first_at_the_limit', () async {
      await browse(library());
      final month = cache
          .listSync(recursive: true)
          .whereType<File>()
          .where((file) => file.path.endsWith('month.json'))
          .first;
      final bytes = month.parent.listSync().fold(
        0,
        (sum, entry) => sum + entry.statSync().size,
      );
      final small = library(limit: bytes + 1);
      await small.listTimelineBuckets();
      await small.written;
      expect(await offlineMonths(), ['2026-07']);
    });

    test('a_month_that_goes_while_trimming_costs_no_other_month', () async {
      await browse(library());
      final used = cache
          .listSync(recursive: true)
          .whereType<File>()
          .where((file) => file.path.contains('/m-'))
          .fold(0, (sum, file) => sum + file.lengthSync());
      final june = 'm-${base64Url.encode(utf8.encode('2026-06'))}'.replaceAll(
        '=',
        '',
      );
      var gone = false;
      late Future<void> Function() onJuneListed;
      await IOOverrides.runZoned(
        () async {
          final small = library(limit: used - 1);
          Future<void> loseJuly() async {
            if (gone) return;
            gone = true;
            home.monthProblem = ('not-found', 404);
            await expectLater(
              small.getTimelineBucket('2026-07'),
              throwsA(isA<StubeProblem>()),
            );
          }

          onJuneListed = loseJuly;
          await small.listTimelineBuckets();
          await small.written;
        },
        createDirectory: (path) {
          final real = Zone.root.run(() => Directory(path));
          return path.endsWith(june)
              ? _ListedDirectory(real, () => onJuneListed())
              : real;
        },
      );
      expect(gone, isTrue);
      expect(await offlineMonths(), ['2026-06']);
    });

    test('nothing_is_saved_after_suspend_or_for_a_replaced_session', () async {
      final leaving = library();
      await leaving.suspend();
      await browse(leaving);
      await browse(library(isCurrent: () => home.paths.length < 3))
          .onError<StateError>((_, _) {});
      expect(
        cache.existsSync()
            ? cache
                  .listSync(recursive: true)
                  .whereType<File>()
                  .where((file) => file.path.contains('/m-'))
            : const <File>[],
        isEmpty,
      );
    });

    for (final (what, first, next) in [
      ('another session', 'session-1', 'session-2'),
      ('the same session', 'session-1', 'session-1'),
      ('no session id', '', ''),
    ]) {
      test('a_later_sign_in_never_reads_what_a_sign_out_left: $what', () async {
        session = (await phone.seed(account: signedIn(sid: first)))!;
        await browse(library());
        session = (await phone.seed(account: signedIn(sid: next)))!;
        home.reachable = false;
        await expectLater(
          library().listTimelineBuckets(),
          throwsA(isA<http.ClientException>()),
        );
        home.reachable = true;
        final later = library();
        await later.listTimelineBuckets();
        await later.written;
        expect(
          cache.listSync(recursive: true).whereType<File>(),
          hasLength(1),
          reason: 'the leftovers are deleted, only the new index is there',
        );
      });
    }

    test('a_month_is_read_from_the_phone_when_the_connection_drops', () async {
      await browse(library());
      final dropping = library();
      await dropping.listTimelineBuckets();
      home.reachable = false;
      final month = await dropping.getTimelineBucket('2026-07');
      expect(month.items.single.id, _july);
      expect(dropping.offline.value, isTrue);
    });

    test('the_limit_holds_while_browsing', () async {
      final small = library(limit: 400);
      await browse(small);
      final used = cache
          .listSync(recursive: true)
          .whereType<File>()
          .where((file) => file.path.contains('/m-'))
          .fold(0, (sum, file) => sum + file.lengthSync());
      expect(used, inExclusiveRange(0, 401));
      expect(await offlineMonths(), ['2026-07']);
    });

    test('a_damaged_month_is_not_listed', () async {
      await browse(library());
      final months = cache
          .listSync(recursive: true)
          .whereType<File>()
          .where((file) => file.path.endsWith('month.json'))
          .toList();
      expect(months, hasLength(greaterThan(1)));
      months
          .firstWhere((file) => file.readAsStringSync().contains(_july))
          .writeAsStringSync('{');
      final listed = await offlineMonths();
      expect(listed, hasLength(months.length - 1));
      expect(listed, isNot(contains('2026-07')));
    });

    test('a_damaged_file_counts_as_not_saved', () async {
      await browse(library());
      for (final file in cache.listSync(recursive: true).whereType<File>()) {
        file.writeAsStringSync('{');
      }
      home.reachable = false;
      await expectLater(
        library().listTimelineBuckets(),
        throwsA(isA<http.ClientException>()),
      );
    });
  });
}
