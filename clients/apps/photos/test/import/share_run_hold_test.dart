// The share that goes on after the person leaves the app (photos-share-import 7.1): the foreground
// service of "Back up now" is held while a share runs, and let go when none does.

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/run_keeper.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/share_run_hold.dart';

final class _Keeper implements RunKeeper {
  final calls = <String>[];
  bool allows = true;
  final sizes = <int?>[];
  VoidCallback? lost;

  @override
  Future<bool> hold() async {
    calls.add('hold');
    return allows;
  }

  @override
  Future<void> show({
    required int done,
    required int? total,
    int bytes = 0,
    int? bytesTotal,
    String? words,
    int? bar,
  }) async {
    calls.add('show $done of $total');
    sizes.add(bytesTotal);
  }

  @override
  Future<void> release() async => calls.add('release');

  @override
  set onLost(VoidCallback? callback) => lost = callback;
}

ImportProgress at(
  ImportPhase phase, {
  int total = 3,
  int settled = 0,
  String batch = 'b1',
  String? pausedFor,
  bool goesOnByItself = false,
  (int, int) bytes = (0, 0),
}) => ImportProgress(
  batchId: batch,
  phase: phase,
  total: total,
  settled: settled,
  leftOut: 0,
  bytesDone: bytes.$1,
  bytesTotal: bytes.$2,
  pausedFor: pausedFor,
  goesOnByItself: goesOnByItself,
);

void main() {
  late _Keeper keeper;
  late StreamController<ImportProgress> events;

  setUp(() {
    keeper = _Keeper();
    events = StreamController<ImportProgress>.broadcast(sync: true);
  });
  tearDown(() => events.close());

  ShareRunHold hold([List<ImportProgress> now = const []]) => ShareRunHold(
    progress: events.stream,
    readings: () => now,
    keeper: keeper,
  );

  testWidgets('queue_continues_after_the_app_is_backgrounded', (tester) async {
    hold();
    events.add(at(ImportPhase.preparing));
    await tester.pump();
    events.add(at(ImportPhase.sending, settled: 1));
    await tester.pump(const Duration(hours: 1));

    expect(keeper.calls, ['hold', 'show 0 of 3', 'show 1 of 3']);

    events.add(at(ImportPhase.done, settled: 3));
    await tester.pump();
    expect(keeper.calls.last, 'release');
  });

  testWidgets('a share that already runs is held from the start', (
    tester,
  ) async {
    hold([at(ImportPhase.sending, settled: 2)]);
    await tester.pump();

    expect(keeper.calls, ['hold', 'show 2 of 3']);
  });

  testWidgets('several shares are one hold with one count', (tester) async {
    hold();
    events.add(at(ImportPhase.sending, batch: 'b1'));
    await tester.pump();
    events.add(at(ImportPhase.queued, batch: 'b2', total: 5));
    events.add(at(ImportPhase.done, batch: 'b1', settled: 3));
    await tester.pump();

    expect(keeper.calls.where((c) => c == 'hold'), hasLength(1));
    expect(keeper.calls, isNot(contains('release')));
    expect(keeper.calls.last, 'show 3 of 8');
  });

  for (final reason in ['waiting_for_wifi', 'roaming']) {
    testWidgets('a share that waits for $reason is let go at once', (
      tester,
    ) async {
      hold();
      events.add(at(ImportPhase.sending));
      await tester.pump();
      events.add(
        at(ImportPhase.paused, pausedFor: reason, goesOnByItself: true),
      );
      await tester.pump();

      expect(keeper.calls.last, 'release');
    });
  }

  testWidgets('a share that waits for the person is let go at once', (
    tester,
  ) async {
    hold();
    events.add(at(ImportPhase.sending));
    await tester.pump();
    events.add(at(ImportPhase.paused, pausedFor: 'held'));
    await tester.pump();

    expect(keeper.calls.last, 'release');
  });

  testWidgets(
    'a short wait for the server keeps the hold, a long one lets it go',
    (tester) async {
      final waiting = at(
        ImportPhase.paused,
        pausedFor: 'unavailable',
        goesOnByItself: true,
      );
      hold();
      events.add(at(ImportPhase.sending));
      await tester.pump();
      events.add(waiting);
      await tester.pump(const Duration(seconds: 90));
      events.add(at(ImportPhase.sending, settled: 1));
      await tester.pump(const Duration(minutes: 5));
      expect(keeper.calls, isNot(contains('release')));

      events.add(waiting);
      await tester.pump(const Duration(seconds: 90));
      events.add(waiting);
      await tester.pump(const Duration(seconds: 31));
      expect(keeper.calls.last, 'release');
    },
  );

  testWidgets('no_notification_permission_still_imports_in_foreground', (
    tester,
  ) async {
    // A phone that refuses the hold is asked once per run, not for every file.
    keeper.allows = false;
    hold();
    events.add(at(ImportPhase.sending));
    await tester.pump();
    events.add(at(ImportPhase.sending, settled: 1));
    await tester.pump();

    expect(keeper.calls, ['hold']);

    events.add(at(ImportPhase.done, settled: 3));
    events.add(at(ImportPhase.sending, batch: 'b2'));
    await tester.pump();
    expect(keeper.calls.where((c) => c == 'hold'), hasLength(2));
  });

  testWidgets('job_stop_leaves_items_resumable', (tester) async {
    // Android takes the hold back: nothing of the share is touched, and it is asked again only
    // for the next run.
    hold();
    events.add(at(ImportPhase.sending));
    await tester.pump();
    keeper.lost!();
    events.add(at(ImportPhase.sending, settled: 1));
    await tester.pump();

    expect(keeper.calls, ['hold', 'show 0 of 3']);
  });

  testWidgets('the bytes are said only while every share knows its size', (
    tester,
  ) async {
    hold();
    events.add(at(ImportPhase.sending, batch: 'b1', bytes: (40, 40)));
    await tester.pump();
    // The second waits its turn: its size is not known, so the bytes would look done.
    events.add(at(ImportPhase.queued, batch: 'b2'));
    await tester.pump();

    expect(keeper.sizes, [40, null]);

    events.add(at(ImportPhase.sending, batch: 'b2', bytes: (0, 60)));
    await tester.pump();
    expect(keeper.sizes.last, 100);
  });

  testWidgets('a disposed hold lets go', (tester) async {
    final held = hold();
    events.add(at(ImportPhase.sending));
    await tester.pump();
    held.dispose();
    events.add(at(ImportPhase.sending, batch: 'b2'));
    await tester.pump();

    expect(keeper.calls, ['hold', 'show 0 of 3', 'release']);
  });

  group('one service, two owners', () {
    const channel = MethodChannel('dev.stube.photos/run');

    test(
      'each call says whose hold it is, and a loss is told to both',
      () async {
        TestWidgetsFlutterBinding.ensureInitialized();
        debugDefaultTargetPlatformOverride = TargetPlatform.android;
        final messenger =
            TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
        final calls = <(String, Object?)>[];
        messenger.setMockMethodCallHandler(channel, (call) async {
          calls.add((call.method, (call.arguments as Map?)?['owner']));
          return call.method == 'hold' ? true : null;
        });
        addTearDown(() {
          messenger.setMockMethodCallHandler(channel, null);
          debugDefaultTargetPlatformOverride = null;
        });
        final lost = <String>[];
        final backup = MethodChannelRunKeeper()
          ..onLost = () => lost.add('backup');
        final share = MethodChannelRunKeeper.share()
          ..onLost = () => lost.add('share');

        await backup.hold();
        await share.hold();
        await share.show(done: 1, total: 2);
        await share.release();

        expect(calls, [
          ('hold', 'backup'),
          ('hold', 'share'),
          ('show', 'share'),
          ('release', 'share'),
        ]);

        await messenger.handlePlatformMessage(
          channel.name,
          channel.codec.encodeMethodCall(const MethodCall('lost')),
          (_) {},
        );
        expect(lost, unorderedEquals(['backup', 'share']));
      },
    );

    test('an iPhone holds nothing for a share', () async {
      TestWidgetsFlutterBinding.ensureInitialized();
      debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
      addTearDown(() => debugDefaultTargetPlatformOverride = null);

      expect(await MethodChannelRunKeeper.share().hold(), isFalse);
    });
  });
}
