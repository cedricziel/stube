// What the Dart side asks the Android free-space reader and how it reads the answer, at the
// binary messenger. What the filesystem then reports is a device check.

import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/resource_staging.dart';
import 'package:photos/backup/staging_space.dart';

const _channel = MethodChannel('dev.stube.photos/staging_space');
const _gib = 1 << 30;

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  late List<MethodCall> calls;
  late Future<Object?> Function(MethodCall) answer;
  final directory = Directory('/data/user/0/dev.stube.photos/cache/staging');

  setUp(() {
    calls = [];
    answer = (_) async => 5 * _gib;
    messenger.setMockMethodCallHandler(_channel, (call) {
      calls.add(call);
      return answer(call);
    });
  });
  tearDown(() => messenger.setMockMethodCallHandler(_channel, null));

  test(
    'the_free_space_is_asked_for_the_staging_directory_every_time',
    () async {
      final free = freeBytesOf(directory);

      expect(await free(), 5 * _gib);
      answer = (_) async => 7 * _gib;
      expect(await free(), 7 * _gib);

      expect(calls.map((c) => c.method), ['freeBytes', 'freeBytes']);
      expect(calls.first.arguments, {'path': directory.path});
    },
  );

  test('a_reserve_is_kept_back_and_never_below_zero', () async {
    expect(await freeBytesOf(directory, reserve: 2 * _gib)(), 3 * _gib);
    expect(await freeBytesOf(directory, reserve: 9 * _gib)(), 0);
  });

  test('zero_is_a_real_answer', () async {
    answer = (_) async => 0;

    expect(await freeBytesOf(directory)(), 0);
  });

  for (final bad in <String, Object?>{
    'null': null,
    'a_string': '1024',
    'a_double': 1024.5,
    'a_negative': -1,
    'a_list': [1],
  }.entries) {
    test('${bad.key}_is_a_failure_not_a_number', () async {
      answer = (_) async => bad.value;

      await expectLater(
        freeBytesOf(directory)(),
        throwsA(isA<StagingSpaceFailure>()),
      );
    });
  }

  test('a_platform_error_is_a_failure_that_names_no_path', () async {
    answer = (_) async => throw PlatformException(
      code: 'platform',
      message: directory.path,
      details: directory.path,
    );

    final failure = await freeBytesOf(
      directory,
    )().then<Object>((_) => 'no error', onError: (Object e) => e);

    expect(failure, isA<StagingSpaceFailure>());
    expect(failure.toString(), isNot(contains('staging')));
  });

  test('a_missing_plugin_is_a_failure', () async {
    messenger.setMockMethodCallHandler(_channel, null);

    await expectLater(
      freeBytesOf(directory)(),
      throwsA(isA<StagingSpaceFailure>()),
    );
  });

  test('a_reading_below_the_reserve_stops_a_copy_before_it_reads', () async {
    answer = (_) async => _gib - 1;
    var opened = false;

    final result = await stageResource(
      open: () {
        opened = true;
        return const Stream.empty();
      },
      directory: Directory.systemTemp,
      freeBytes: freeBytesOf(directory),
    );

    expect(result, isA<NotEnoughSpace>());
    expect(opened, isFalse);
  });
}
