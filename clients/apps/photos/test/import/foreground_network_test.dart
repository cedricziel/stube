// The phone's network, as the import sees it (photos-share-import 4.3, spec "No network"): a run
// reads the conditions fresh before it starts, and a batch that paused for the network goes on by
// itself when the network allows it. The conditions are the queue's claim reader (`rig.now`).

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/send_gate.dart';

import 'foreground_support.dart';
import 'support.dart';

void main() {
  late Harness h;
  var reads = 0;
  Future<void> Function() reading = () async {};

  SendConditions at(NetworkLink link) => SendConditions(
    network: NetworkState(link: link),
    session: ada,
    household: 'h1',
  );

  Future<void> open() async {
    h = await Harness.open(
      refreshConditions: () async {
        reads++;
        await reading();
      },
      networkRetryEvery: const Duration(milliseconds: 30),
    );
    h.bridge.items = 1;
    h.bridge.declared[0] = 40;
  }

  setUp(() {
    reads = 0;
    reading = () async {};
  });
  tearDown(() => h.dispose());

  test('a_run_reads_the_conditions_fresh_before_it_starts', () async {
    await open();
    // What the cache holds after the app sat behind another one: no network.
    h.rig.now = at(NetworkLink.none);
    reading = () async => h.rig.now = at(NetworkLink.wifi);

    await h.engine.submit(await h.stage());
    await h.engine.whenIdle();

    expect(reads, greaterThan(0));
    expect(h.events.last.phase, ImportPhase.done, reason: 'no stale "offline"');
    expect(h.server.uploadCount, 1);
  });

  test(
    'a_batch_paused_for_the_network_goes_on_by_itself_when_it_returns',
    () async {
      await open();
      h.rig.now = at(NetworkLink.none);

      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      expect(h.events.last.phase, ImportPhase.paused);
      expect(h.events.last.pausedFor, 'offline');
      expect(h.server.uploadCount, 0);

      h.rig.now = at(NetworkLink.wifi);
      await until(() => h.events.last.phase == ImportPhase.done);

      expect(h.server.uploadCount, 1, reason: 'once, with no Resume');
    },
  );

  test(
    'a_batch_stays_paused_while_the_network_still_does_not_allow_it',
    () async {
      await open();
      h.rig.now = at(NetworkLink.none);

      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      final before = reads;
      await Future<void>.delayed(const Duration(milliseconds: 200));

      expect(reads, greaterThan(before), reason: 'it looks again');
      expect(h.events.last.phase, ImportPhase.paused);
      expect(h.server.uploadCount, 0);
    },
  );

  test(
    'a_pause_for_another_reason_is_not_retried_by_the_network_watch',
    () async {
      await open();
      h.rig.now = SendConditions(
        network: const NetworkState(link: NetworkLink.wifi),
        session: ada,
        household: 'h2',
      );

      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      expect(h.events.last.pausedFor, 'household_mismatch');
      final before = reads;
      await Future<void>.delayed(const Duration(milliseconds: 200));

      expect(reads, before, reason: 'nothing is watched for it');
      expect(h.events.last.phase, ImportPhase.paused);
    },
  );
}
