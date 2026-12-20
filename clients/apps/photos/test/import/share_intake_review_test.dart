import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_intake.dart';
import 'package:photos/import/staging_area.dart';

import 'cancel_support.dart';
import 'share_intake_support.dart';
import 'support.dart';

// Review findings on the Dart share intake (photos-share-import 4.2b): nothing
// is copied after the generation ended while an await was pending, a platform
// that says the share is gone is a typed outcome and not an exception, and a
// failed cleanup never refunds on the platform's word.
void main() {
  late Rig rig;
  late Reader reader;
  late FakeBridge bridge;
  late ShareIntake intake;
  var batches = 0;

  setUp(() async {
    batches = 0;
    rig = await Rig.open();
    reader = Reader();
    bridge = FakeBridge();
    intake = ShareIntake(
      gate: ShareGate(read: reader.call, area: rig.area, queue: rig.queue),
      bridge: bridge,
      newBatchId: () => 'b${++batches}',
    );
  });
  tearDown(() async {
    await bridge.dispose();
    await rig.dispose();
    rig.stagingWorld.dispose();
  });

  Future<StageOutcome> stage() => intake.stage(bridge.active!, h1, 1);
  int count(String what) => bridge.log.where((l) => l == what).length;

  group('the fence is asked again after a held free-space read', () {
    test(
      'sign_out_while_the_free_space_read_is_held_makes_no_native_call',
      () async {
        final held = Completer<int>();
        final reading = Completer<void>();
        final area = rig.stagingWorld.area(
          ada,
          epoch: rig.queue.epoch,
          freeSpace: () {
            reading.complete();
            return held.future;
          },
        );
        intake = ShareIntake(
          gate: ShareGate(read: reader.call, area: area, queue: rig.queue),
          bridge: bridge,
          newBatchId: () => 'b${++batches}',
        );

        final out = stage();
        await reading.future;
        rig.queue.closeForSignOut();
        held.complete(1 << 40);

        expect(await out, isA<StageRefused>());
        expect(
          bridge.copies,
          isEmpty,
          reason: 'no copyItem, so no provider open',
        );
        expect(count('copyItem'), 0);
        expect(
          area.accountDirectory.existsSync()
              ? area.accountDirectory.listSync()
              : <FileSystemEntity>[],
          isEmpty,
        );
        expect(await area.stagedBytes(), 0);
      },
    );

    test(
      'a_denied_check_after_the_read_leaks_no_reservation_and_stages_nothing',
      () async {
        final held = Completer<int>();
        final reading = Completer<void>();
        var allowed = true;
        var first = true;
        final area = rig.stagingWorld.area(
          ada,
          bounds: const StagingBounds(maxBytes: 1000, freeSpaceFloor: 0),
          epoch: rig.queue.epoch,
          freeSpace: () {
            if (first) {
              first = false;
              reading.complete();
              return held.future;
            }
            return Future.value(1 << 40);
          },
        );
        final item = PlatformItem(
          id: 's0',
          displayName: 'a',
          mediaType: 'image/jpeg',
          part: 'single',
          size: 10,
        );
        final rooms = <int>[];
        Future<PlatformCopy> copy(PlatformCall call) async {
          rooms.add(call.capRoom);
          File('${call.directory.path}/${call.item.id}')
              .writeAsBytesSync(List.filled(10, 1));
          return const PlatformCopied(10);
        }

        final out = area.stageCopied(
          'b1',
          [item],
          copy,
          mayCreate: () async => allowed,
        );
        await reading.future;
        allowed = false;
        held.complete(1 << 40);

        await expectLater(out, throwsA(isA<StagingFenced>()));
        expect(rooms, isEmpty, reason: 'the native copy was never called');
        expect(await area.stagedBytes(), 0);
        expect(area.accountDirectory.listSync(), isEmpty);

        allowed = true;
        await area.stageCopied(
          'b2',
          [item],
          copy,
          mayCreate: () async => allowed,
        );
        expect(
          rooms.single,
          1000,
          reason: 'nothing stayed reserved by the refused call',
        );
      },
    );
  });

  group('a platform that says the share is gone is a typed outcome', () {
    for (final entry in {
      'not_active': Ineligible.shareEnded,
      'cancelled': Ineligible.shareEnded,
      'unknown_share': Ineligible.shareEnded,
      'not_eligible': Ineligible.shareEnded,
      'busy': Ineligible.unavailable,
      'internal': Ineligible.unavailable,
    }.entries) {
      test('markEligible_throws_${entry.key}', () async {
        bridge.onMarkEligible = () async =>
            throw PlatformException(code: entry.key);

        final out = await stage();

        expect(
          out,
          isA<StageRefused>()
              .having((o) => o.reason, 'reason', entry.value)
              .having((o) => o.platformCode, 'code', entry.key),
        );
        expect(count('describe'), 0);
        expect(count('copyItem'), 0);
        expect(count('finish'), 1, reason: 'finished exactly once');
        expect(count('cancel'), 0);
        expect(await rig.area.stagedBytes(), 0);
      });

      test('describe_throws_${entry.key}', () async {
        bridge.onDescribe = () async =>
            throw PlatformException(code: entry.key);

        final out = await stage();

        expect(
          out,
          isA<StageRefused>()
              .having((o) => o.reason, 'reason', entry.value)
              .having((o) => o.platformCode, 'code', entry.key),
        );
        expect(count('copyItem'), 0);
        expect(count('finish'), 1);
        expect(count('cancel'), 0);
        expect(
          rig.area.accountDirectory.existsSync()
              ? rig.area.accountDirectory.listSync()
              : <FileSystemEntity>[],
          isEmpty,
        );
      });
    }

    test('a_missing_plugin_is_unavailable_and_not_an_exception', () async {
      bridge.onMarkEligible = () async =>
          throw MissingPluginException('no handler');

      final out = await stage();

      expect(
        out,
        isA<StageRefused>().having(
          (o) => o.reason,
          'reason',
          Ineligible.unavailable,
        ),
      );
      expect(count('finish'), 1);
    });

    test('an_error_that_is_not_the_platforms_is_still_cancelled_finished_and_rethrown', () async {
      bridge.onDescribe = () async => throw StateError('boom');

      await expectLater(stage(), throwsStateError);

      expect(bridge.log.sublist(bridge.log.length - 2), ['cancel', 'finish']);
      expect(count('finish'), 1);
    });
  });

  group('the gate is asked again after the permit', () {
    test(
      'sign_out_while_markEligible_is_held_makes_no_describe_and_no_copy',
      () async {
        final held = Completer<void>();
        final asked = Completer<void>();
        bridge.onMarkEligible = () {
          asked.complete();
          return held.future;
        };

        final out = stage();
        await asked.future;
        rig.queue.closeForSignOut();
        held.complete();

        expect(await out, isA<StageRefused>());
        expect(count('describe'), 0);
        expect(count('copyItem'), 0);
        expect(count('finish'), 1);
      },
    );

    test('an_account_that_signed_out_in_the_reader_while_markEligible_is_held_copies_nothing', () async {
      final held = Completer<void>();
      final asked = Completer<void>();
      bridge.onMarkEligible = () {
        asked.complete();
        return held.future;
      };

      final out = stage();
      await asked.future;
      reader.answer = view(accounts: const []);
      held.complete();

      expect(await out, isA<StageRefused>());
      expect(count('describe'), 0);
      expect(count('copyItem'), 0);
      expect(count('finish'), 1);
    });
  });

  group('cleanup_failed never refunds on the platform word', () {
    for (final retained in [0, -5, 20, 1 << 40]) {
      test(
        'retainedBytes_${retained}_with_a_deletable_batch_gives_back_exactly_what_was_held',
        () async {
          final area = rig.stagingWorld.area(
            ada,
            bounds: const StagingBounds(maxBytes: 1000, freeSpaceFloor: 0),
            epoch: rig.queue.epoch,
          );
          intake = ShareIntake(
            gate: ShareGate(read: reader.call, area: area, queue: rig.queue),
            bridge: bridge,
            newBatchId: () => 'b${++batches}',
          );
          bridge.items = 1;
          bridge.onCopy = (index, dir, name) async {
            File('$dir/$name.tmp').writeAsBytesSync(List.filled(20, 1));
            throw PlatformCopyFailed('cleanup_failed', retainedBytes: retained);
          };

          expect(
            await stage(),
            isA<StageRefused>().having(
              (o) => o.reason,
              'reason',
              Ineligible.unavailable,
            ),
          );
          expect(
            await area.stagedBytes(),
            0,
            reason: 'the batch directory is gone',
          );

          bridge.onCopy = null;
          bridge.eligible = false;
          bridge.active = const NativeShare(shareId: 2, itemCount: 1);
          expect(await stage(), isA<Staged>());
          expect(
            bridge.copies.last.capRoom,
            bridge.copies.first.capRoom,
            reason: 'the full reservation came back, once',
          );
        },
      );

      test(
        'retainedBytes_${retained}_with_an_undeletable_batch_stays_charged_whatever_it_says',
        () async {
          if (isRoot()) return;
          final area = rig.stagingWorld.area(
            ada,
            bounds: const StagingBounds(maxBytes: 100, freeSpaceFloor: 0),
            epoch: rig.queue.epoch,
          );
          intake = ShareIntake(
            gate: ShareGate(read: reader.call, area: area, queue: rig.queue),
            bridge: bridge,
            newBatchId: () => 'b${++batches}',
          );
          bridge.items = 1;
          Directory? locked;
          bridge.onCopy = (index, dir, name) async {
            File('$dir/$name.tmp').writeAsBytesSync(List.filled(20, 1));
            locked = Directory(dir);
            lock(dir);
            throw PlatformCopyFailed('cleanup_failed', retainedBytes: retained);
          };
          addTearDown(() => locked == null ? null : unlock(locked!.path));

          await stage();
          bridge.onCopy = null;
          bridge.declared[0] = 90;
          bridge.eligible = false;
          bridge.active = const NativeShare(shareId: 3, itemCount: 1);
          final again = await stage() as Staged;

          expect(again.result.refused, {
            's0': StagingRefusal.cap,
          }, reason: 'the 20 bytes that stay still count');
          unlock(locked!.path);
          locked!.deleteSync(recursive: true);
        },
      );
    }

    test('an_undeletable_lost_batch_keeps_its_whole_reservation_while_another_copy_is_in_flight', () async {
      if (isRoot()) return;
      final area = rig.stagingWorld.area(
        ada,
        bounds: const StagingBounds(maxBytes: 1000, freeSpaceFloor: 0),
        epoch: rig.queue.epoch,
      );
      intake = ShareIntake(
        gate: ShareGate(read: reader.call, area: area, queue: rig.queue),
        bridge: bridge,
        newBatchId: () => 'b${++batches}',
      );
      // Another share is mid-copy, so the ledgers are not re-read from the disk.
      final hold = Completer<void>();
      final other = area.stageShare('hold', [
        IncomingItem(
          id: 'h',
          displayName: 'h',
          mediaType: 'image/jpeg',
          part: 'single',
          size: 10,
          open: () async* {
            yield List<int>.filled(10, 1);
            await hold.future;
          },
        ),
      ]);
      await Future<void>.delayed(const Duration(milliseconds: 20));
      bridge.items = 1;
      Directory? locked;
      bridge.onCopy = (index, dir, name) async {
        File('$dir/$name.tmp').writeAsBytesSync(List.filled(20, 1));
        locked = Directory(dir);
        lock(dir);
        throw const PlatformCopyFailed('cleanup_failed', retainedBytes: 20);
      };
      addTearDown(() => locked == null ? null : unlock(locked!.path));

      await stage();
      bridge.onCopy = null;
      bridge.eligible = false;
      bridge.active = const NativeShare(shareId: 2, itemCount: 1);
      final again = await stage();

      expect(
        again,
        isA<StageFull>(),
        reason: 'nothing was given back for a batch that is still on the disk',
      );
      expect(
        bridge.copies,
        hasLength(1),
        reason: 'the second share made no native call',
      );
      unlock(locked!.path);
      locked!.deleteSync(recursive: true);
      hold.complete();
      await other;
    });
  });

  group('the adapter reads retainedBytes closed', () {
    final binding = TestWidgetsFlutterBinding.ensureInitialized();
    const channel = MethodChannel(shareIntakeChannelName);
    late MethodChannelShareIntake bridge2;
    Object? details;
    setUp(() {
      binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, (
        call,
      ) async {
        throw PlatformException(
          code: 'cleanup_failed',
          message: '/secret/path',
          details: details,
        );
      });
      bridge2 = MethodChannelShareIntake(channel: channel);
    });
    tearDown(
      () => binding.defaultBinaryMessenger.setMockMethodCallHandler(
        channel,
        null,
      ),
    );

    Future<PlatformCopyFailed> failed() async {
      try {
        await bridge2.copyItem(
          shareId: 1,
          index: 0,
          directory: '/d',
          name: 's0',
          capRoom: 1,
          spaceRoom: 1,
          declaredSize: -1,
        );
      } on PlatformCopyFailed catch (e) {
        return e;
      }
      throw StateError('no failure');
    }

    for (final entry in <String, ({Object? details, int want})>{
      'a_number': (details: {'retainedBytes': 70000}, want: 70000),
      'a_double': (details: {'retainedBytes': 70000.0}, want: 70000),
      'a_string': (details: {'retainedBytes': 'lots'}, want: 0),
      'negative': (details: {'retainedBytes': -5}, want: 0),
      'infinite': (details: {'retainedBytes': double.infinity}, want: 0),
      'not_a_number': (details: {'retainedBytes': double.nan}, want: 0),
      'missing': (details: {'other': 1}, want: 0),
      'no_details': (details: null, want: 0),
      'details_not_a_map': (details: 'retainedBytes', want: 0),
    }.entries) {
      test(
        'cleanup_failed_with_${entry.key}_keeps_the_code_and_a_safe_number',
        () async {
          details = entry.value.details;

          final e = await failed();

          expect(e.code, 'cleanup_failed');
          expect(e.retainedBytes, entry.value.want);
          expect(e.toString(), isNot(contains('secret')));
        },
      );
    }
  });
}
