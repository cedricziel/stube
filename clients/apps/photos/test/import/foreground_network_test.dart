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
      'a_server_that_stays_down_is_asked_again_slowly_for_as_long_as_it_is',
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
        await Future<void>.delayed(const Duration(milliseconds: 700));
        final first = h.rig.plannerServer.lookups.length;
        await Future<void>.delayed(const Duration(milliseconds: 700));
        final second = h.rig.plannerServer.lookups.length;

        expect(
          second,
          greaterThan(first + 2),
          reason: 'it does not give up after a few tries',
        );
        expect(second, lessThan(60), reason: 'but never asks at every tick');

        h.rig.plannerServer.lookupDown = false;
        await until(() => h.events.last.phase == ImportPhase.done);
        expect(h.server.uploadCount, 1, reason: 'with no Resume');
      },
    );

    test('a_wait_that_is_over_is_not_resumed_at_every_tick_when_the_run_gets_nowhere', () async {
      await open();
      h.rig.now = wifi();
      h.server.loseResponse = creation;
      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      expect(h.events.last.pausedFor, 'network');

      // The item's wait is over, but the run stops before it reaches the item.
      int resumes() =>
          h.events.where((e) => e.phase == ImportPhase.queued).length;
      final before = resumes();
      h.rig.landingFiles.linksFail.add('stube:files:folder:0');
      h.rig.clock = h.rig.clock.add(const Duration(hours: 1));
      await Future<void>.delayed(const Duration(milliseconds: 400));

      final again = resumes() - before;
      expect(again, greaterThan(0), reason: 'it is asked again');
      expect(
        again,
        lessThan(8),
        reason: 'with a growing wait, not at every 30 ms tick',
      );

      h.server.loseResponse = null;
      h.rig.landingFiles.linksFail.clear();
      await until(() => h.events.last.phase == ImportPhase.done);
    });

    test('a_batch_held_for_the_person_is_not_resumed_by_the_watch', () async {
      await open();
      h.rig.now = wifi();
      h.rig.landingFiles.shares['stube:files:folder:0'] = 1;

      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      expect(h.events.last.pausedFor, 'folder_shared');
      final asked = h.rig.landingFiles.calls;
      final read = reads;

      await Future<void>.delayed(const Duration(milliseconds: 400));

      expect(h.rig.landingFiles.calls, asked, reason: 'nothing is asked again');
      expect(reads, read, reason: 'nothing is watched for it');
      expect(h.events.last.phase, ImportPhase.paused);
    });

    test(
      'a_folder_the_server_could_not_be_asked_about_is_asked_again',
      () async {
        await open();
        h.rig.now = wifi();
        h.rig.landingFiles.linksFail.add('stube:files:folder:0');

        await h.engine.submit(await h.stage());
        await h.engine.whenIdle();
        expect(h.events.last.pausedFor, 'folder_unknown');

        h.rig.landingFiles.linksFail.clear();
        await until(() => h.events.last.phase == ImportPhase.done);
        expect(h.server.uploadCount, 1, reason: 'with no Resume');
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

  // The reading says it, so a screen never has to guess from the reason's name which pauses end
  // without the person (the tray and the row show "Paused", or that the person is needed).
  group('the reading says whether the run goes on by itself', () {
    SendConditions wifi() => at(NetworkLink.wifi);
    bool creation(Seen r) => r.method == 'POST' && r.path == '/api/v1/uploads';

    Future<void> shareAndPause() async {
      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      expect(h.events.last.phase, ImportPhase.paused);
    }

    test('an_upload_that_loses_the_network_mid_file_waits_by_itself', () async {
      await open();
      h.rig.now = wifi();
      h.server.loseResponse = creation;

      await shareAndPause();

      expect(h.events.last.pausedFor, 'network');
      expect(h.events.last.goesOnByItself, isTrue);
    });

    test('no_connection_waits_by_itself', () async {
      await open();
      h.rig.now = at(NetworkLink.none);

      await shareAndPause();

      expect(h.events.last.pausedFor, 'offline');
      expect(h.events.last.goesOnByItself, isTrue);
    });

    test(
      'a_folder_the_server_could_not_be_asked_about_waits_by_itself',
      () async {
        await open();
        h.rig.now = wifi();
        h.rig.landingFiles.linksFail.add('stube:files:folder:0');

        await shareAndPause();

        expect(h.events.last.pausedFor, 'folder_unknown');
        expect(h.events.last.goesOnByItself, isTrue);
      },
    );

    test('a_refusal_waits_for_the_person', () async {
      await open();
      h.rig.now = wifi();
      h.server.failWith = (r) => creation(r) ? 403 : null;

      await shareAndPause();

      expect(h.events.last.pausedFor, 'access');
      expect(h.events.last.goesOnByItself, isFalse);
    });

    test('another_household_and_a_shared_folder_wait_for_the_person', () async {
      await open();
      h.rig.now = SendConditions(
        network: const NetworkState(link: NetworkLink.wifi),
        session: ada,
        household: 'h2',
      );
      await shareAndPause();
      expect(h.events.last.pausedFor, 'household_mismatch');
      expect(h.events.last.goesOnByItself, isFalse);
      await h.dispose();

      await open();
      h.rig.now = wifi();
      h.rig.landingFiles.shares['stube:files:folder:0'] = 1;
      await shareAndPause();
      expect(h.events.last.pausedFor, 'folder_shared');
      expect(h.events.last.goesOnByItself, isFalse);
    });

    // The watch is what ends a wait, so when it stops looking at a paused run the reading says
    // what the run waits for now and that it no longer goes on by itself.
    test(
      'a_run_the_watch_stops_looking_at_says_what_it_waits_for_now',
      () async {
        await open();
        h.rig.now = at(NetworkLink.none);
        await shareAndPause();
        expect(h.events.last.pausedFor, 'offline');
        expect(h.events.last.goesOnByItself, isTrue);

        h.rig.now = SendConditions(
          network: const NetworkState(link: NetworkLink.wifi),
          session: ada,
          household: 'h2',
        );
        await until(() => h.events.last.pausedFor != 'offline');

        expect(h.events.last.pausedFor, 'household_mismatch');
        expect(h.events.last.goesOnByItself, isFalse);
      },
    );

    test(
      'the_only_open_item_parked_for_storage_is_not_a_wait_for_the_network',
      () async {
        await open();
        h.rig.now = at(NetworkLink.none);
        await shareAndPause();
        expect(h.events.last.goesOnByItself, isTrue);
        await h.rig.queue.database.customStatement(
          "UPDATE import_item SET reason = 'insufficient_storage', next_attempt_at = NULL",
        );

        h.rig.now = wifi();
        await until(() => !h.events.last.goesOnByItself);

        expect(h.events.last.phase, ImportPhase.paused);
        expect(h.events.last.pausedFor, 'insufficient_storage');
      },
    );

    test(
      'a_watch_that_cannot_read_the_queue_stops_saying_it_goes_on',
      () async {
        await open();
        h.rig.now = at(NetworkLink.none);
        await shareAndPause();
        expect(h.events.last.goesOnByItself, isTrue);

        await h.rig.queue.database.close();
        await until(() => !h.events.last.goesOnByItself);

        expect(
          h.events.last.pausedFor,
          'offline',
          reason: 'nothing newer is known',
        );
      },
    );

    test('a_reading_that_is_not_paused_never_says_it', () async {
      await open();
      h.rig.now = wifi();

      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();

      expect(h.events.last.phase, ImportPhase.done);
      expect(h.events.every((p) => !p.goesOnByItself), isTrue);
    });
  });
}
