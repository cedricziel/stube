import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';

const _keys = ['2026-07', '2026-06', '2026-05', '2026-04', '2026-03'];

void main() {
  test('photos_library_loads_months_newest_first', () async {
    final calls = <String>[];
    final loader = _loader(
      readBuckets: () async {
        calls.add('index');
        return _bucketList();
      },
      readMonth: (key) async {
        calls.add(key);
        return _month(key);
      },
    );
    addTearDown(loader.dispose);

    await loader.loadLatest();

    expect(calls, ['index', '2026-07']);
    expect(loader.monthKeys, _keys);
    expect(loader.activeMonthKey, '2026-07');
    expect(loader.loadedMonths.keys, ['2026-07']);
  });

  test('photos_library_keeps_successful_empty_month_body', () async {
    final loader = _loader(
      readBuckets: () async => _bucketList(),
      readMonth: (key) async =>
          PhotosTimelineBucketContents.fromJson({'items': <Object>[]}),
    );
    addTearDown(loader.dispose);

    await loader.loadLatest();

    expect(loader.loadedMonths, {'2026-07': isEmpty});
    expect(loader.monthErrors, isEmpty);
  });

  test('photos_library_indexes_exact_renditions_and_invalidates_membership', () async {
    final ids = List.generate(
      256,
      (index) =>
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-${index.toRadixString(16).padLeft(12, '0')}',
    );
    final itemJson = [
      for (final id in [...ids, ids.first])
        {
          'archived': false,
          'favourite': false,
          'has_motion': false,
          'id': id,
          'kind': 'photo',
          'taken_local': '2026-07-05T23:30:00',
          'thumb_v': 'v1',
        },
    ];
    final loader = _loader(
      readBuckets: () async => _bucketList(),
      readMonth: (key) async =>
          PhotosTimelineBucketContents.fromJson({'items': itemJson}),
    );
    addTearDown(loader.dispose);

    await loader.loadLatest();
    final original = loader.captureAcceptedMonth('2026-07')!;
    final items = loader.loadedMonths['2026-07']!;
    expect(loader.indexedRenditionCount(original), ids.length);
    expect(
      items.every((item) => loader.containsAcceptedItem(original, item)),
      isTrue,
    );
    expect(
      loader.containsAcceptedRendition(original, ids.last, 'v2'),
      isFalse,
      reason: 'membership includes the exact thumbnail version',
    );

    final duplicate = items.first;
    expect(loader.removeAcceptedItem(original, duplicate), isTrue);
    expect(loader.containsAcceptedItem(original, duplicate), isTrue);
    expect(loader.removeAcceptedItem(original, duplicate), isTrue);
    expect(loader.containsAcceptedItem(original, duplicate), isFalse);

    await loader.loadLatest();
    final refreshed = loader.captureAcceptedMonth('2026-07')!;
    expect(refreshed, isNot(same(original)));
    expect(loader.containsAcceptedItem(original, items[1]), isFalse);
    expect(loader.containsAcceptedItem(refreshed, items[1]), isTrue);

    await loader.activateMonth('2026-06');
    await loader.loadOlderThan('2026-06');
    await loader.activateMonth('2026-05');
    expect(loader.isAcceptedMonth(refreshed), isFalse);
    expect(loader.containsAcceptedItem(refreshed, items[1]), isFalse);
    expect(loader.indexedRenditionCount(refreshed), isNull);
  });

  test('photos_library_replaces_smaller_or_empty_month_body', () async {
    const orderedIds = [
      'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7',
      'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
      'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6',
    ];
    var monthReads = 0;
    final loader = _loader(
      readBuckets: () async => _bucketList(),
      readMonth: (key) async {
        monthReads++;
        return switch (monthReads) {
          1 => _monthWithIds(key, orderedIds),
          2 => _monthWithIds(key, [
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6',
          ]),
          _ => PhotosTimelineBucketContents.fromJson({'items': <Object>[]}),
        };
      },
    );
    addTearDown(loader.dispose);

    await loader.loadLatest();
    expect(loader.loadedMonths['2026-07']!.map((item) => item.id), orderedIds);

    await loader.loadLatest();
    expect(loader.loadedMonths['2026-07'], hasLength(1));
    expect(
      loader.loadedMonths['2026-07']!.single.id,
      'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6',
    );

    await loader.loadLatest();
    expect(loader.loadedMonths, {'2026-07': isEmpty});
    expect(loader.monthErrors, isEmpty);
  });

  test('photos_library_loads_older_months_on_scroll', () async {
    final calls = <String>[];
    final loader = _loader(
      readBuckets: () async => _bucketList(),
      readMonth: (key) async {
        calls.add(key);
        return _month(key);
      },
    );
    addTearDown(loader.dispose);
    await loader.loadLatest();

    await loader.loadOlderThan('2026-07');

    expect(calls, ['2026-07', '2026-06']);
    expect(loader.loadedMonths.keys, ['2026-07', '2026-06']);
    expect(
      loader.loadedMonths['2026-06']!.single.takenLocal,
      '2026-06-05T23:30:00',
    );
  });

  test('photos_library_retains_only_three_month_bodies', () async {
    final loader = _loader(
      readBuckets: () async => _bucketList(),
      readMonth: (key) async => _month(key),
    );
    addTearDown(loader.dispose);
    await loader.loadLatest();
    await loader.loadOlderThan('2026-07');
    await loader.activateMonth('2026-06');
    await loader.loadOlderThan('2026-06');
    await loader.activateMonth('2026-05');
    await loader.loadOlderThan('2026-05');

    expect(loader.activeMonthKey, '2026-05');
    expect(loader.loadedMonths.keys, ['2026-06', '2026-05', '2026-04']);
    expect(loader.loadedMonths, hasLength(3));
  });

  test('keeps_the_months_in_view_and_one_each_side', () async {
    final loader = _loader(
      readBuckets: () async => _bucketList(),
      readMonth: (key) async => _month(key),
    );
    addTearDown(loader.dispose);
    await loader.loadLatest();

    await loader.showMonths('2026-06', '2026-05');

    expect(loader.activeMonthKey, '2026-06');
    expect(loader.loadedMonths.keys, [
      '2026-07',
      '2026-06',
      '2026-05',
      '2026-04',
    ]);

    await loader.showMonths('2026-04', '2026-04');
    expect(loader.loadedMonths.keys, ['2026-05', '2026-04', '2026-03']);
  });

  test('a_jump_drops_months_and_their_requests_left_behind', () async {
    final asked = <String>[];
    final responses = <String, Completer<PhotosTimelineBucketContents>>{};
    final loader = _loader(
      readBuckets: () async => _bucketList(),
      readMonth: (key) {
        if (key == '2026-07' && asked.isEmpty) {
          asked.add(key);
          return Future.value(_month(key));
        }
        asked.add(key);
        return (responses[key] = Completer()).future;
      },
    );
    addTearDown(loader.dispose);
    await loader.loadLatest();

    // Four months to read, three at a time: the fourth waits.
    final before = loader.showMonths('2026-06', '2026-04');
    expect(asked, ['2026-07', '2026-06', '2026-05', '2026-04']);
    final after = loader.showMonths('2026-03', '2026-03');
    for (final key in ['2026-06', '2026-05', '2026-04']) {
      responses[key]!.complete(_month(key));
    }
    await pumpEventQueue();
    responses['2026-03']!.complete(_month('2026-03'));
    await Future.wait([before, after]);
    await pumpEventQueue();

    // The three reads under way finish and are dropped, except the neighbor.
    expect(loader.loadedMonths.keys, ['2026-04', '2026-03']);
  });

  test('showing_months_again_does_not_retry_a_failed_one', () async {
    var reads = 0;
    final loader = _loader(
      readBuckets: () async => _bucketList(),
      readMonth: (key) async {
        if (key != '2026-06') return _month(key);
        reads++;
        throw StateError('no network');
      },
    );
    addTearDown(loader.dispose);
    await loader.loadLatest();

    await loader.showMonths('2026-06', '2026-06');
    await loader.showMonths('2026-06', '2026-06');

    expect(reads, 1);
    expect(loader.monthErrors.keys, ['2026-06']);
  });

  test('photos_library_never_exceeds_three_bucket_requests', () async {
    final started = <String, Completer<void>>{
      for (final key in _keys) key: Completer<void>(),
    };
    final responses = <String, Completer<PhotosTimelineBucketContents>>{
      for (final key in _keys) key: Completer<PhotosTimelineBucketContents>(),
    };
    var active = 0;
    var maximum = 0;
    final loader = _loader(
      readBuckets: () async => _bucketList(),
      readMonth: (key) {
        if (key == '2026-07') return Future.value(_month(key));
        active++;
        if (active > maximum) maximum = active;
        started[key]!.complete();
        return responses[key]!.future.whenComplete(() => active--);
      },
    );
    addTearDown(loader.dispose);
    await loader.loadLatest();

    final activeMonth = loader.activateMonth('2026-05');
    final newer = loader.loadMonth('2026-06');
    final older = loader.loadMonth('2026-04');
    await Future.wait<void>([
      started['2026-05']!.future,
      started['2026-06']!.future,
      started['2026-04']!.future,
    ]);

    final queued = loader.activateMonth('2026-03');
    await Future<void>.delayed(Duration.zero);

    expect(started['2026-03']!.isCompleted, isFalse);
    expect(loader.inFlightMonthRequests, 3);
    expect(maximum, 3);

    responses['2026-06']!.complete(_month('2026-06'));
    await started['2026-03']!.future;
    expect(maximum, 3);

    for (final key in ['2026-05', '2026-04', '2026-03']) {
      responses[key]!.complete(_month(key));
    }
    await Future.wait<void>([activeMonth, newer, older, queued]);
    expect(loader.inFlightMonthRequests, 0);
    expect(maximum, 3);
    expect(loader.loadedMonths.keys, unorderedEquals(['2026-04', '2026-03']));
  });

  test('photos_library_deduplicates_month_requests', () async {
    final started = Completer<void>();
    final response = Completer<PhotosTimelineBucketContents>();
    var juneRequests = 0;
    final loader = _loader(
      readBuckets: () async => _bucketList(),
      readMonth: (key) {
        if (key == '2026-06') {
          juneRequests++;
          started.complete();
          return response.future;
        }
        return Future.value(_month(key));
      },
    );
    addTearDown(loader.dispose);
    await loader.loadLatest();

    final first = loader.loadOlderThan('2026-07');
    await started.future;
    final duplicate = loader.loadOlderThan('2026-07');
    expect(identical(first, duplicate), isTrue);
    expect(juneRequests, 1);

    response.complete(_month('2026-06'));
    await Future.wait<void>([first, duplicate]);
  });

  test('photos_library_retries_failed_month_request', () async {
    var juneRequests = 0;
    final loader = _loader(
      readBuckets: () async => _bucketList(),
      readMonth: (key) async {
        if (key == '2026-06' && ++juneRequests == 1) {
          throw const StubeProblem(
            type: 'urn:stube:problem:unavailable',
            title: 'Try again',
            status: 503,
          );
        }
        return _month(key);
      },
    );
    addTearDown(loader.dispose);
    await loader.loadLatest();

    await loader.loadOlderThan('2026-07');
    expect(loader.monthErrors['2026-06'], isA<StubeProblem>());
    await loader.loadMonth('2026-06');

    expect(juneRequests, 2);
    expect(loader.monthErrors, isEmpty);
    expect(loader.loadedMonths['2026-06'], isNotNull);
  });

  test('photos_library_ignores_stale_month_generation', () async {
    final started = Completer<void>();
    final response = Completer<PhotosTimelineBucketContents>();
    var generation = 1;
    final loader = _loader(
      readBuckets: () async => _bucketList(),
      readMonth: (key) {
        if (key == '2026-06') {
          started.complete();
          return response.future;
        }
        return Future.value(_month(key));
      },
      refreshGeneration: () => generation,
    );
    addTearDown(loader.dispose);
    await loader.loadLatest();
    final pending = loader.loadOlderThan('2026-07');
    await started.future;
    generation++;
    response.complete(_month('2026-06'));
    await pending;

    expect(loader.monthKeys, isEmpty);
    expect(loader.loadedMonths, isEmpty);
    expect(loader.activeMonthKey, isNull);
  });

  test('photos_library_ignores_stale_month_session', () async {
    final started = Completer<void>();
    final response = Completer<PhotosTimelineBucketContents>();
    var sessionCurrent = true;
    final loader = _loader(
      readBuckets: () async => _bucketList(),
      readMonth: (key) {
        if (key == '2026-06') {
          started.complete();
          return response.future;
        }
        return Future.value(_month(key));
      },
      isSessionCurrent: () => sessionCurrent,
    );
    addTearDown(loader.dispose);
    await loader.loadLatest();
    final pending = loader.loadOlderThan('2026-07');
    await started.future;
    sessionCurrent = false;
    response.complete(_month('2026-06'));
    await pending;

    expect(loader.monthKeys, isEmpty);
    expect(loader.loadedMonths, isEmpty);
    expect(loader.activeMonthKey, isNull);
  });

  test('photos_library_ignores_stale_month_errors', () async {
    final started = Completer<void>();
    final response = Completer<PhotosTimelineBucketContents>();
    var generation = 1;
    final loader = _loader(
      readBuckets: () async => _bucketList(),
      readMonth: (key) {
        if (key == '2026-06') {
          started.complete();
          return response.future;
        }
        return Future.value(_month(key));
      },
      refreshGeneration: () => generation,
    );
    addTearDown(loader.dispose);
    await loader.loadLatest();
    final pending = loader.loadOlderThan('2026-07');
    await started.future;
    generation++;
    response.completeError(
      const StubeProblem(
        type: 'urn:stube:problem:unavailable',
        title: 'Stale failure',
        status: 503,
      ),
    );
    await pending;

    expect(loader.monthErrors, isEmpty);
    expect(loader.loadedMonths, isEmpty);
    expect(loader.monthKeys, isEmpty);
  });

  test('photos_library_new_refresh_owns_pending_bucket_index', () async {
    final firstStarted = Completer<void>();
    final first = Completer<PhotosTimelineBucketList>();
    final secondStarted = Completer<void>();
    final second = Completer<PhotosTimelineBucketList>();
    var generation = 1;
    var reads = 0;
    final loader = _loader(
      readBuckets: () {
        reads++;
        if (reads == 1) {
          firstStarted.complete();
          return first.future;
        }
        secondStarted.complete();
        return second.future;
      },
      readMonth: (key) async => _month(key),
      refreshGeneration: () => generation,
    );
    addTearDown(loader.dispose);

    final oldRefresh = loader.loadLatest();
    await firstStarted.future;
    expect(identical(loader.loadLatest(), oldRefresh), isTrue);
    generation++;
    final newRefresh = loader.loadLatest();
    await secondStarted.future;
    second.complete(_bucketListFor(['2026-08', '2026-07']));
    await newRefresh;
    first.complete(_bucketList());
    await oldRefresh;

    expect(reads, 2);
    expect(loader.monthKeys, ['2026-08', '2026-07']);
    expect(loader.loadedMonths.keys, ['2026-08']);
  });

  test('photos_library_new_refresh_ignores_old_index_error', () async {
    final oldStarted = Completer<void>();
    final oldIndex = Completer<PhotosTimelineBucketList>();
    var generation = 1;
    var reads = 0;
    final loader = _loader(
      readBuckets: () {
        if (++reads == 1) {
          oldStarted.complete();
          return oldIndex.future;
        }
        return Future.value(_bucketListFor(['2026-08']));
      },
      readMonth: (key) async => _month(key),
      refreshGeneration: () => generation,
    );
    addTearDown(loader.dispose);

    final oldRefresh = loader.loadLatest();
    await oldStarted.future;
    generation++;
    await loader.loadLatest();
    oldIndex.completeError(
      const StubeProblem(
        type: 'urn:stube:problem:unavailable',
        title: 'Stale index failure',
        status: 503,
      ),
    );
    await oldRefresh;

    expect(loader.monthKeys, ['2026-08']);
    expect(loader.indexError, isNull);
    expect(loader.loadedMonths.keys, ['2026-08']);
  });

  test(
    'photos_library_deduplicates_refresh_until_active_body_settles',
    () async {
      final bodyStarted = Completer<void>();
      final body = Completer<PhotosTimelineBucketContents>();
      var indexReads = 0;
      var monthReads = 0;
      final loader = _loader(
        readBuckets: () async {
          indexReads++;
          return _bucketList();
        },
        readMonth: (key) {
          monthReads++;
          if (!bodyStarted.isCompleted) bodyStarted.complete();
          return body.future;
        },
      );
      addTearDown(loader.dispose);

      final first = loader.loadLatest();
      var firstSettled = false;
      unawaited(first.then((_) => firstSettled = true));
      await bodyStarted.future;
      final second = loader.loadLatest();

      expect(identical(first, second), isTrue);
      expect(indexReads, 1);
      expect(monthReads, 1);
      await Future<void>.delayed(Duration.zero);
      expect(firstSettled, isFalse);

      body.complete(_month('2026-07'));
      await Future.wait<void>([first, second]);
      expect(firstSettled, isTrue);
    },
  );

  test('photos_library_refresh_hides_old_month_bodies_before_reload', () async {
    final replacementStarted = Completer<void>();
    final replacement = Completer<PhotosTimelineBucketContents>();
    var indexReads = 0;
    final loader = _loader(
      readBuckets: () async {
        indexReads++;
        return indexReads == 1 ? _bucketList() : _bucketListFor(['2026-08']);
      },
      readMonth: (key) {
        if (key == '2026-08') {
          replacementStarted.complete();
          return replacement.future;
        }
        return Future.value(_month(key));
      },
    );
    addTearDown(loader.dispose);
    await loader.loadLatest();

    final refresh = loader.loadLatest();
    await replacementStarted.future;
    expect(loader.monthKeys, ['2026-08']);
    expect(loader.loadedMonths, isEmpty);

    replacement.complete(_month('2026-08'));
    await refresh;
    expect(loader.loadedMonths.keys, ['2026-08']);
  });

  test(
    'photos_library_defers_navigation_until_replacement_index_accepts',
    () async {
      final replacementIndexStarted = Completer<void>();
      final replacementIndex = Completer<PhotosTimelineBucketList>();
      final replacementBodyStarted = Completer<void>();
      final replacementBody = Completer<PhotosTimelineBucketContents>();
      final monthReads = <String>[];
      var indexReads = 0;
      final loader = _loader(
        readBuckets: () {
          indexReads++;
          if (indexReads == 1) return Future.value(_bucketList());
          replacementIndexStarted.complete();
          return replacementIndex.future;
        },
        readMonth: (key) {
          monthReads.add(key);
          if (key == '2026-08') {
            replacementBodyStarted.complete();
            return replacementBody.future;
          }
          return Future.value(_month(key));
        },
      );
      addTearDown(loader.dispose);
      await loader.loadLatest();

      final refresh = loader.loadLatest();
      await replacementIndexStarted.future;
      final activation = loader.activateMonth('2026-06');
      final older = loader.loadOlderThan('2026-07');
      final month = loader.loadMonth('2026-06');
      final activationError = expectLater(activation, throwsArgumentError);
      final monthError = expectLater(month, throwsArgumentError);
      expect(monthReads, ['2026-07']);

      replacementIndex.complete(_bucketListFor(['2026-08']));
      await replacementBodyStarted.future;
      await older;
      await activationError;
      await monthError;
      expect(loader.monthKeys, ['2026-08']);
      expect(monthReads, ['2026-07', '2026-08']);

      replacementBody.complete(_month('2026-08'));
      await refresh;
    },
  );

  test('photos_library_evicted_attempt_does_not_dedupe_on_reentry', () async {
    final responses = <String, List<Completer<PhotosTimelineBucketContents>>>{
      for (final key in _keys) key: [Completer<PhotosTimelineBucketContents>()],
    };
    final calls = <String, int>{};
    var maximum = 0;
    var active = 0;
    final loader = _loader(
      readBuckets: () async => _bucketList(),
      readMonth: (key) {
        final count = calls.update(key, (n) => n + 1, ifAbsent: () => 1);
        if (key == '2026-07') return Future.value(_month(key));
        if (key == '2026-05' && count == 2) {
          responses[key]!.add(Completer<PhotosTimelineBucketContents>());
        }
        active++;
        if (active > maximum) maximum = active;
        return responses[key]![count - 1].future.whenComplete(() => active--);
      },
    );
    addTearDown(loader.dispose);
    await loader.loadLatest();

    final may = loader.activateMonth('2026-05');
    final june = loader.loadMonth('2026-06');
    final april = loader.loadMonth('2026-04');
    await Future<void>.delayed(Duration.zero);
    expect(loader.inFlightMonthRequests, 3);

    final movedToJuly = loader.activateMonth('2026-07');
    final reenteredMay = loader.activateMonth('2026-05');
    expect(calls['2026-05'], 1);
    expect(loader.inFlightMonthRequests, 3);
    await movedToJuly;

    responses['2026-05']![0].complete(_month('2026-05'));
    await may;
    await Future<void>.delayed(Duration.zero);
    expect(calls['2026-05'], 2);
    expect(loader.inFlightMonthRequests, 3);
    expect(maximum, 3);
    expect(loader.loadedMonths.containsKey('2026-05'), isFalse);

    responses['2026-05']![1].complete(_month('2026-05'));
    responses['2026-06']![0].complete(_month('2026-06'));
    responses['2026-04']![0].complete(_month('2026-04'));
    await Future.wait<void>([reenteredMay, june, april]);
    expect(loader.loadedMonths['2026-05'], isNotNull);
    expect(maximum, 3);
  });

  test('photos_library_reentrant_clear_prevents_unowned_dispatch', () async {
    var bucketReads = 0;
    final indexLoader = _loader(
      readBuckets: () async {
        bucketReads++;
        return _bucketList();
      },
      readMonth: (key) async => _month(key),
    );
    var clearedIndex = false;
    indexLoader.addListener(() {
      if (!clearedIndex && indexLoader.isLoadingIndex) {
        clearedIndex = true;
        indexLoader.clear();
      }
    });
    await indexLoader.loadLatest();
    expect(bucketReads, 0);
    expect(indexLoader.monthKeys, isEmpty);
    indexLoader.dispose();

    var monthReads = 0;
    final monthLoader = _loader(
      readBuckets: () async => _bucketList(),
      readMonth: (key) async {
        monthReads++;
        return _month(key);
      },
    );
    await monthLoader.loadLatest();
    var clearedMonth = false;
    monthLoader.addListener(() {
      if (!clearedMonth && monthLoader.isLoadingMonth('2026-06')) {
        clearedMonth = true;
        monthLoader.clear();
      }
    });
    await monthLoader.loadMonth('2026-06');
    expect(monthReads, 1);
    expect(monthLoader.monthKeys, isEmpty);
    expect(monthLoader.inFlightMonthRequests, 0);
    monthLoader.dispose();
  });

  test(
    'photos_library_navigation_drops_context_after_listener_reset',
    () async {
      final activationReads = <String>[];
      final activationLoader = _loader(
        readBuckets: () async => _bucketList(),
        readMonth: (key) async {
          activationReads.add(key);
          return _month(key);
        },
      );
      await activationLoader.loadLatest();
      var clearOnActivation = false;
      activationLoader.addListener(() {
        if (!clearOnActivation &&
            activationLoader.activeMonthKey == '2026-06') {
          clearOnActivation = true;
          activationLoader.clear();
        }
      });
      await activationLoader.activateMonth('2026-06');
      expect(activationReads, ['2026-07']);
      expect(activationLoader.monthKeys, isEmpty);
      activationLoader.dispose();

      final olderReads = <String>[];
      var indexReads = 0;
      final olderLoader = _loader(
        readBuckets: () async {
          indexReads++;
          return _bucketList();
        },
        readMonth: (key) async {
          olderReads.add(key);
          return _month(key);
        },
      );
      await olderLoader.loadLatest();
      var resetOnWindowMove = false;
      Future<void>? replacementRefresh;
      olderLoader.addListener(() {
        if (!resetOnWindowMove && olderLoader.activeMonthKey == '2026-06') {
          resetOnWindowMove = true;
          olderLoader.clear();
          replacementRefresh = olderLoader.loadLatest();
        }
      });
      await olderLoader.loadOlderThan('2026-06');
      await replacementRefresh;

      expect(indexReads, 2);
      expect(olderReads, ['2026-07', '2026-07']);
      expect(olderLoader.activeMonthKey, '2026-07');
      olderLoader.dispose();
    },
  );

  test(
    'photos_library_activation_drops_context_after_refresh_listener',
    () async {
      final monthReads = <String>[];
      var indexReads = 0;
      final loader = _loader(
        readBuckets: () async {
          indexReads++;
          return indexReads == 1 ? _bucketList() : _bucketListFor(['2026-08']);
        },
        readMonth: (key) async {
          monthReads.add(key);
          return _month(key);
        },
      );
      await loader.loadLatest();
      var didRefresh = false;
      Future<void>? refresh;
      loader.addListener(() {
        if (!didRefresh && loader.activeMonthKey == '2026-06') {
          didRefresh = true;
          refresh = loader.loadLatest();
        }
      });

      await loader.activateMonth('2026-06');
      await refresh;

      expect(indexReads, 2);
      expect(monthReads, ['2026-07', '2026-08']);
      expect(loader.activeMonthKey, '2026-08');
      loader.dispose();
    },
  );

  test(
    'photos_library_window_move_drops_context_after_refresh_listener',
    () async {
      final monthReads = <String>[];
      var indexReads = 0;
      final loader = _loader(
        readBuckets: () async {
          indexReads++;
          return indexReads == 1 ? _bucketList() : _bucketListFor(['2026-08']);
        },
        readMonth: (key) async {
          monthReads.add(key);
          return _month(key);
        },
      );
      await loader.loadLatest();
      var didRefresh = false;
      Future<void>? refresh;
      loader.addListener(() {
        if (!didRefresh && loader.activeMonthKey == '2026-06') {
          didRefresh = true;
          refresh = loader.loadLatest();
        }
      });

      await loader.loadOlderThan('2026-06');
      await refresh;

      expect(indexReads, 2);
      expect(monthReads, ['2026-07', '2026-08']);
      expect(loader.activeMonthKey, '2026-08');
      loader.dispose();
    },
  );

  test(
    'accepted month identity survives item removal, not a server refresh',
    () async {
      var monthReads = 0;
      final loader = _loader(
        readBuckets: () async => _bucketListFor(['2026-07']),
        readMonth: (key) async => _monthWithIds(
          key,
          monthReads++ == 0
              ? [
                  'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
                  'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6',
                ]
              : const [],
        ),
      );
      addTearDown(loader.dispose);

      await loader.loadLatest();
      final original = loader.captureAcceptedMonth('2026-07')!;
      final originalItems = loader.loadedMonths['2026-07']!;
      expect(loader.isServerEmptyMonth('2026-07'), isFalse);

      expect(loader.removeAcceptedItem(original, originalItems.first), isTrue);
      expect(loader.captureAcceptedMonth('2026-07'), same(original));
      expect(loader.removeAcceptedItem(original, originalItems.last), isTrue);
      expect(loader.loadedMonths['2026-07'], isEmpty);
      expect(loader.isServerEmptyMonth('2026-07'), isFalse);

      await loader.loadLatest();
      final refreshed = loader.captureAcceptedMonth('2026-07')!;
      expect(refreshed, isNot(same(original)));
      expect(loader.isServerEmptyMonth('2026-07'), isTrue);
    },
  );

  test(
    'render snapshot ignores a stale refresh without mutating loader state',
    () async {
      var refresh = 1;
      var notifications = 0;
      final loader = _loader(
        readBuckets: () async => _bucketListFor(['2026-07']),
        readMonth: (key) async => _month(key),
        refreshGeneration: () => refresh,
      )..addListener(() => notifications++);
      addTearDown(loader.dispose);

      await loader.loadLatest();
      final accepted = loader.captureAcceptedMonth('2026-07')!;
      final before = notifications;
      refresh = 2;

      expect(loader.captureAcceptedMonth('2026-07'), isNull);
      expect(loader.acceptedMonths, isEmpty);
      expect(loader.isAcceptedMonth(accepted), isFalse);
      expect(notifications, before);
      expect(loader.loadedMonths['2026-07'], isNotEmpty);

      await loader.loadLatest();
      expect(loader.captureAcceptedMonth('2026-07'), isNotNull);
      expect(notifications, greaterThan(before));
    },
  );

  test(
    'photos_library_quiet_look_keeps_unchanged_months_and_adds_new_ones',
    () async {
      var keys = ['2026-06', '2026-05'];
      final calls = <String>[];
      final loader = _loader(
        readBuckets: () async => _bucketListFor(keys),
        readMonth: (key) async {
          calls.add(key);
          final month = _month(key);
          tagPhotosTimelineBucket(month, '"etag-$key"');
          return month;
        },
      );
      addTearDown(loader.dispose);
      await loader.loadLatest();
      await loader.showMonths('2026-06', '2026-06');
      final june = loader.captureAcceptedMonth('2026-06')!;
      calls.clear();

      keys = ['2026-07', '2026-06', '2026-05'];
      final look = await loader.stageLook();
      expect(loader.monthKeys, ['2026-06', '2026-05']);
      expect(loader.applyLook(look!), isTrue);

      expect(calls, ['2026-07']);
      expect(loader.loadedMonths.keys, ['2026-07', '2026-06', '2026-05']);
      expect(loader.captureAcceptedMonth('2026-06'), same(june));
    },
  );

  test('photos_library_quiet_look_is_dropped_after_a_reload', () async {
    var refresh = 1;
    final loader = _loader(
      readBuckets: () async => _bucketList(),
      readMonth: (key) async => _month(key),
      refreshGeneration: () => refresh,
    );
    addTearDown(loader.dispose);
    await loader.loadLatest();
    final look = await loader.stageLook();

    refresh = 2;
    await loader.loadLatest();

    expect(loader.applyLook(look!), isFalse);
  });

  test('photos_library_quiet_look_reads_a_body_again_that_was_newer_than_the_index', () async {
    // The month changed between the index and its read: the body has a photo
    // the index did not count yet. It is revoked, and the index reads as before.
    var revoked = false;
    var reads = 0;
    final loader = _loader(
      readBuckets: () async => _bucketListFor(['2026-07']),
      readMonth: (key) async {
        reads++;
        final month = _monthWithIds(key, [
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-000000000001',
          if (!revoked)
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-000000000002',
        ]);
        tagPhotosTimelineBucket(month, revoked ? 'etag-$key' : 'newer');
        return month;
      },
    );
    addTearDown(loader.dispose);
    await loader.loadLatest();
    revoked = true;

    expect(loader.applyLook((await loader.stageLook())!), isTrue);

    expect(reads, 2);
    expect(loader.loadedMonths['2026-07'], hasLength(1));
  });
}

PhotosLibraryMonthLoader _loader({
  required Future<PhotosTimelineBucketList> Function() readBuckets,
  required Future<PhotosTimelineBucketContents> Function(String key) readMonth,
  bool Function()? isSessionCurrent,
  int Function()? refreshGeneration,
}) => PhotosLibraryMonthLoader(
  readBuckets: readBuckets,
  readMonth: readMonth,
  isSessionCurrent: isSessionCurrent ?? () => true,
  refreshGeneration: refreshGeneration ?? () => 1,
);

PhotosTimelineBucketList _bucketList() => PhotosTimelineBucketList.fromJson({
  'buckets': [
    for (final key in _keys) {'count': 1, 'etag': 'etag-$key', 'key': key},
  ],
});

PhotosTimelineBucketList _bucketListFor(List<String> keys) =>
    PhotosTimelineBucketList.fromJson({
      'buckets': [
        for (final key in keys) {'count': 1, 'etag': 'etag-$key', 'key': key},
      ],
    });

PhotosTimelineBucketContents _month(String key) => _monthWithIds(key, [
  'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
]);

PhotosTimelineBucketContents _monthWithIds(String key, List<String> ids) =>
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
            'thumb_v': 'v1',
          },
      ],
    });
