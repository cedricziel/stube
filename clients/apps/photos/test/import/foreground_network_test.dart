// The phone's network, as the import sees it (photos-share-import 4.3, spec "No network"): a run
// reads the conditions fresh before it starts, and a batch that paused for the network goes on by
// itself when the network allows it. The conditions are the queue's claim reader (`rig.now`).

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/send_gate.dart';

import 'foreground_support.dart';
import 'real_upload_support.dart' show Seen;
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

  // What a paused batch waits for is read from the queue: the send block, and the waits its items
  // were parked with. The reason the row shows is only what the person is told.
  group('a wait that ends by itself is picked up from the queue', () {
    SendConditions wifi() => at(NetworkLink.wifi);
    bool creation(Seen r) => r.method == 'POST' && r.path == '/api/v1/uploads';

    Future<void> openTwo({
      Duration every = const Duration(milliseconds: 30),
    }) async {
      h = await Harness.open(
        refreshConditions: () async => reads++,
        networkRetryEvery: every,
      );
      h.bridge.items = 2;
      h.bridge.declared[0] = 40;
      h.bridge.declared[1] = 41;
      h.rig.now = wifi();
    }

    test(
      'a_connection_lost_mid_upload_goes_on_when_its_wait_is_over',
      () async {
        await open();
        h.rig.now = wifi();
        h.server.loseResponse = creation;

        await h.engine.submit(await h.stage());
        await h.engine.whenIdle();
        expect(h.events.last.phase, ImportPhase.paused);
        expect(h.events.last.pausedFor, 'network', reason: 'the row says so');
        final asked = h.server.seen.length;

        await Future<void>.delayed(const Duration(milliseconds: 150));
        expect(
          h.server.seen.length,
          asked,
          reason: 'the wait is not cut short',
        );

        h.server.loseResponse = null;
        h.rig.clock = h.rig.clock.add(const Duration(hours: 1));
        await until(() => h.events.last.phase == ImportPhase.done);

        expect(h.server.uploadCount, 1, reason: 'once, with no Resume');
      },
    );

    test('an_earlier_reason_of_the_pass_does_not_hide_a_later_wait', () async {
      await openTwo();
      // The first item is refused for good; the second loses its connection.
      var posts = 0;
      h.server.failWith = (r) => creation(r) && ++posts == 1 ? 403 : null;
      h.server.loseResponse = creation;

      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      expect(
        h.events.last.pausedFor,
        'access',
        reason: 'the first reason is shown',
      );

      h.server.loseResponse = null;
      h.rig.clock = h.rig.clock.add(const Duration(hours: 1));
      await until(() => h.server.uploadCount == 1);
      await h.engine.whenIdle();

      expect(
        h.events.last.pausedFor,
        'access',
        reason: 'the refused item stays refused',
      );
      await Future<void>.delayed(const Duration(milliseconds: 150));
      expect(
        h.server.seen.where(
          (r) => creation(r) && r.headers['upload-length'] == '40',
        ),
        hasLength(1),
        reason: 'the refused item is asked once',
      );
    });

    test('a_failed_lookup_is_asked_again_slowly', () async {
      await open();
      h.rig.now = wifi();
      h.rig.plannerServer.lookupDown = true;

      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      expect(h.events.last.pausedFor, 'unavailable');
      await Future<void>.delayed(const Duration(milliseconds: 400));
      final asked = h.rig.plannerServer.lookups.length;

      expect(asked, greaterThan(1), reason: 'it is asked again');
      expect(asked, lessThan(7), reason: 'with a growing wait, not every tick');

      h.rig.plannerServer.lookupDown = false;
      await until(() => h.events.last.phase == ImportPhase.done);
      expect(h.server.uploadCount, 1);
    });

    test(
      'a_server_that_stays_down_is_given_up_on_until_the_person_acts',
      () async {
        h = await Harness.open(
          refreshConditions: () async => reads++,
          networkRetryEvery: const Duration(milliseconds: 4),
        );
        h.bridge.items = 1;
        h.bridge.declared[0] = 40;
        h.rig.now = wifi();
        h.rig.plannerServer.lookupDown = true;

        await h.engine.submit(await h.stage());
        await h.engine.whenIdle();
        await Future<void>.delayed(const Duration(milliseconds: 2500));
        final asked = h.rig.plannerServer.lookups.length;
        await Future<void>.delayed(const Duration(milliseconds: 300));

        expect(h.rig.plannerServer.lookups.length, asked, reason: 'it stopped');
        expect(h.events.last.phase, ImportPhase.paused);

        h.rig.plannerServer.lookupDown = false;
        await h.engine.resume(h.events.last.batchId);
        await h.engine.whenIdle();
        expect(h.events.last.phase, ImportPhase.done, reason: 'the person can');
      },
    );

    test('a_refusal_only_the_person_can_clear_is_not_tried_again', () async {
      await open();
      h.rig.now = wifi();
      h.server.failWith = (r) => creation(r) ? 403 : null;

      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      expect(h.events.last.pausedFor, 'access');
      final asked = h.server.seen.length;
      final read = reads;

      h.rig.clock = h.rig.clock.add(const Duration(hours: 1));
      await Future<void>.delayed(const Duration(milliseconds: 300));

      expect(h.server.seen.length, asked);
      expect(reads, read, reason: 'nothing is watched for it');
      expect(h.events.last.phase, ImportPhase.paused);
    });
  });
}
