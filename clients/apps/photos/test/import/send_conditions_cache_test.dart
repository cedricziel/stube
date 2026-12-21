import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_queue.dart' show AccountScope;
import 'package:photos/import/send_conditions_cache.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _stamp = ImportSessionStamp(
  scope: _scope,
  household: 'h1',
  tokenGeneration: 1,
  aclEpoch: 0,
);
const _wifi = DeviceConditions(network: NetworkState(link: NetworkLink.wifi));
const _cellular = DeviceConditions(
  network: NetworkState(link: NetworkLink.cellular, metered: true),
);

void main() {
  late Duration now;
  late List<Completer<DeviceConditions>> asked;
  ImportSessionStamp? stamp;
  late SendConditionsCache cache;

  setUp(() {
    now = const Duration(seconds: 100);
    asked = [];
    stamp = _stamp;
    cache = SendConditionsCache(
      read: () {
        final c = Completer<DeviceConditions>();
        asked.add(c);
        return c.future;
      },
      stamp: () => stamp,
      clock: () => now,
      maxAge: const Duration(seconds: 20),
    );
  });

  Future<void> answer(int ask, DeviceConditions reading) async {
    asked[ask].complete(reading);
    await Future<void>.delayed(Duration.zero);
  }

  NetworkLink link() => cache.call().network.link;

  test('nothing read yet is no network', () {
    expect(link(), NetworkLink.none);
  });

  test(
    'a reading that completes within the TTL of its request is believed',
    () async {
      final done = cache.refresh();
      now += const Duration(seconds: 5);
      await answer(0, _wifi);
      await done;
      expect(link(), NetworkLink.wifi);
    },
  );

  test(
    'a read held past the TTL and then answered Wi-Fi is not fresh',
    () async {
      final done = cache.refresh();
      now += const Duration(seconds: 21);
      await answer(0, _wifi);
      await done;
      expect(link(), NetworkLink.none);
    },
  );

  test('a reading ages from its request: it stops being believed when the TTL passes', () async {
    final done = cache.refresh();
    now += const Duration(seconds: 15);
    await answer(0, _wifi);
    await done;
    expect(link(), NetworkLink.wifi);
    now += const Duration(seconds: 6);
    expect(link(), NetworkLink.none);
  });

  test('a clock that went backwards rejects the reading', () async {
    final done = cache.refresh();
    await answer(0, _wifi);
    await done;
    expect(link(), NetworkLink.wifi);
    now -= const Duration(seconds: 1);
    expect(link(), NetworkLink.none);
  });

  test(
    'a newer request supersedes an older answer that arrives late',
    () async {
      final old = cache.refresh();
      now += const Duration(seconds: 2);
      final newer = cache.refresh();
      await answer(1, _cellular);
      await newer;
      expect(link(), NetworkLink.cellular);

      await answer(0, _wifi);
      await old;

      expect(link(), NetworkLink.cellular);
    },
  );

  test(
    'an older answer that arrives before the newer one is replaced by it',
    () async {
      final old = cache.refresh();
      final newer = cache.refresh();
      await answer(0, _wifi);
      await old;
      await answer(1, _cellular);
      await newer;
      expect(link(), NetworkLink.cellular);
    },
  );

  test('a failed read forgets the last answer', () async {
    final first = cache.refresh();
    await answer(0, _wifi);
    await first;
    final second = cache.refresh();
    asked[1].completeError(StateError('no'));
    await second;
    expect(link(), NetworkLink.none);
  });

  test(
    'the session and household are the binding now, never the reading',
    () async {
      final done = cache.refresh();
      await answer(0, _wifi);
      await done;
      expect(cache.call().session, _scope);
      expect(cache.call().household, 'h1');

      stamp = null;
      expect(cache.call().session, isNull);
      expect(cache.call().household, isNull);
      expect(link(), NetworkLink.wifi);
    },
  );

  test('a stopped cache says no network and takes no late answer', () async {
    final done = cache.refresh();
    cache.stop();
    await answer(0, _wifi);
    await done;
    expect(link(), NetworkLink.none);
  });
}
