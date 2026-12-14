import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/photos_library_month_loader.dart';
import 'package:stube_core/stube_core.dart';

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

  test('photos_library_loads_older_months_on_scroll_in_server_order', () async {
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

    expect(loader.inFlightMonthRequests, 3);
    expect(maximum, 3);
    for (final key in ['2026-05', '2026-06', '2026-04']) {
      responses[key]!.complete(_month(key));
    }
    await Future.wait<void>([activeMonth, newer, older]);
    expect(loader.loadedMonths, hasLength(3));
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

PhotosTimelineBucketContents _month(String key) =>
    PhotosTimelineBucketContents.fromJson({
      'items': [
        {
          'archived': false,
          'favourite': false,
          'has_motion': false,
          'id': 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
          'kind': 'photo',
          'taken_local': '$key-05T23:30:00',
          'thumb_v': 'v1',
        },
      ],
    });
