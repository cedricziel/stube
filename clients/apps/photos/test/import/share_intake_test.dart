import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_intake.dart';
import 'package:photos/import/staging_area.dart';

import 'cancel_support.dart';
import 'share_intake_support.dart';
import 'support.dart';

// Design D8, D12 and D14, task 4.2b (Dart side): the Android platform copies a
// share's items one call at a time into the batch Dart owns, and no URI is
// opened before the eligibility check said yes.
void main() {
  late Rig rig;
  late Reader reader;
  late FakeBridge bridge;
  late ShareGate gate;
  late ShareIntake intake;
  var batches = 0;

  ShareIntake make(StagingArea area, [ShareGate? use]) {
    gate = use ?? ShareGate(read: reader.call, area: area, queue: rig.queue);
    return ShareIntake(
      gate: gate,
      bridge: bridge,
      newBatchId: () => 'b${++batches}',
    );
  }

  setUp(() async {
    batches = 0;
    rig = await Rig.open();
    reader = Reader();
    bridge = FakeBridge();
    intake = make(rig.area);
  });
  tearDown(() async {
    await bridge.dispose();
    await rig.dispose();
    rig.stagingWorld.dispose();
  });

  Future<StageOutcome> stage([NativeShare? share]) =>
      intake.stage(share ?? bridge.active!, h1, 1);

  StagingArea small({int maxBytes = 100}) => rig.stagingWorld.area(
    ada,
    bounds: StagingBounds(maxBytes: maxBytes, freeSpaceFloor: 0),
    epoch: rig.queue.epoch,
  );

  group('items the platform leaves out', () {
    test(
      'the_names_of_what_is_not_a_photo_or_video_reach_the_staged_outcome',
      () async {
        bridge
          ..items = 4
          ..active = const NativeShare(shareId: 1, itemCount: 4)
          ..names[1] = 'report.pdf'
          ..leftOut[1] = 'not_media'
          ..names[3] = 'mystery'
          ..leftOut[3] = 'type_unknown';

        final out = await stage();

        out as Staged;
        expect(out.unsupported, ['report.pdf']);
        expect(out.unidentified, [
          'mystery',
        ], reason: 'nothing is claimed of it');
        expect(
          [for (final i in out.result.staged) i.displayName],
          ['IMG_0.jpg', 'IMG_2.jpg'],
        );
        expect(
          [for (final c in bridge.copies) c.index],
          [0, 2],
          reason: 'an item left out is never asked for',
        );
      },
    );

    test(
      'an_item_the_intent_refused_and_the_provider_named_is_counted_once',
      () async {
        // A PDF declared as one at the intent is refused there and is also named by its provider.
        bridge
          ..items = 2
          ..active = const NativeShare(
            shareId: 1,
            itemCount: 2,
            refused: [(index: 1, reason: 'not_media')],
          )
          ..names[1] = 'report.pdf'
          ..leftOut[1] = 'not_media';

        final out = await stage();

        out as Staged;
        expect(out.unsupported, ['report.pdf']);
        expect(out.unreadable, isEmpty, reason: 'not again as an unnamed item');
      },
    );

    test('an_item_the_intent_refused_with_no_name_is_still_counted', () async {
      bridge
        ..items = 2
        ..active = const NativeShare(
          shareId: 1,
          itemCount: 2,
          refused: [(index: 1, reason: 'no_uri')],
        );

      final out = await stage();

      out as Staged;
      expect(out.unreadable, ['Unnamed item']);
    });

    test(
      'a_share_with_nothing_left_to_add_stages_nothing_and_names_what_it_left',
      () async {
        bridge
          ..items = 1
          ..active = const NativeShare(shareId: 1, itemCount: 1)
          ..names[0] = 'report.pdf'
          ..leftOut[0] = 'not_media';

        final out = await stage();

        out as Staged;
        expect(out.result.staged, isEmpty);
        expect(out.unsupported, ['report.pdf']);
        expect(bridge.copies, isEmpty);
      },
    );
  });

  group('what could not be staged is carried to the sheet', () {
    test('items_the_platform_cut_at_its_cap_are_counted', () async {
      bridge.active = const NativeShare(shareId: 1, itemCount: 2, leftOut: 30);

      final out = await stage();

      expect((out as Staged).pastCap, 30);
    });

    test('an_unreadable_item_and_one_without_room_are_named', () async {
      bridge
        ..items = 4
        ..active = const NativeShare(shareId: 1, itemCount: 4)
        ..names[1] = 'broken.jpg'
        ..names[2] = 'huge.mov'
        ..onCopy = (index, directory, name) async => switch (index) {
          1 => const NativeUnreadable('denied'),
          2 => const NativeBudgetStop('no_space'),
          _ => null,
        };

      final out = await stage();

      out as Staged;
      expect(out.unreadable, ['broken.jpg']);
      expect(out.noSpace, ['huge.mov']);
      expect(
        [for (final i in out.result.staged) i.displayName],
        ['IMG_0.jpg', 'IMG_3.jpg'],
      );
    });

    test(
      'items_a_provider_was_too_slow_for_are_named_apart_from_unreadable',
      () async {
        bridge
          ..items = 4
          ..active = const NativeShare(shareId: 1, itemCount: 4)
          ..names[1] = 'cloud.mov'
          ..names[2] = 'shared'
          ..leftOut[2] = 'timeout'
          ..onCopy = (index, directory, name) async =>
              index == 1 ? const NativeUnreadable('timeout') : null;

        final out = await stage();

        out as Staged;
        expect(out.tooSlow, [
          'cloud.mov',
          'Unnamed item',
        ], reason: 'the name is told when it is known');
        expect(out.unreadable, isEmpty, reason: 'it is not a bad file');
        expect(
          [for (final i in out.result.staged) i.displayName],
          ['IMG_0.jpg', 'IMG_3.jpg'],
        );
      },
    );

    test('an_item_without_a_free_place_to_open_is_named_as_too_slow', () async {
      bridge
        ..items = 2
        ..active = const NativeShare(shareId: 1, itemCount: 2)
        ..names[1] = 'busy.mov'
        ..onCopy = (index, directory, name) async =>
            index == 1 ? const NativeUnreadable('busy') : null;

      final out = await stage();

      out as Staged;
      expect(out.tooSlow, ['busy.mov']);
      expect(out.unreadable, isEmpty);
    });

    test('an_item_over_the_staging_byte_cap_is_named', () async {
      bridge
        ..items = 2
        ..active = const NativeShare(shareId: 1, itemCount: 2)
        ..names[1] = 'big.mov'
        ..declared[0] = 10
        ..declared[1] = 90;
      intake = make(small(maxBytes: 50));

      final out = await stage();

      out as Staged;
      expect(out.overSize, ['big.mov']);
    });

    test('items_the_intent_alone_refused_are_counted_as_unreadable', () async {
      bridge.active = const NativeShare(
        shareId: 1,
        itemCount: 2,
        refused: [
          (index: 2, reason: 'no_uri'),
          (index: 3, reason: 'not_content_uri'),
          (index: 4, reason: 'duplicate'),
        ],
      );

      final out = await stage();

      out as Staged;
      expect(
        out.unreadable,
        hasLength(2),
        reason: 'a repeated item is the same item, not a loss',
      );
    });
  });

  group('the eligibility check comes first', () {
    for (final entry in {
      'no_account': view(accounts: const []),
      'no_household': view(accounts: const [], unbound: {ada}),
      'module_off': view(moduleOn: false),
    }.entries) {
      test(
        'no_uri_is_opened_before_the_eligibility_check (${entry.key})',
        () async {
          reader.answer = entry.value;

          final out = await stage();

          expect(out, isA<StageRefused>());
          expect(bridge.log, [
            'finish',
          ], reason: 'not even the permit was asked');
          expect(bridge.providerCalls, 0);
          expect(bridge.copies, isEmpty);
        },
      );
    }

    test('no_account_leaves_zero_staged_bytes_and_zero_requests', () async {
      reader.answer = view(accounts: const []);

      await stage();

      expect(rig.area.accountDirectory.existsSync(), isFalse);
      expect(await rig.area.stagedBytes(), 0);
      expect(rig.uploads.calls, isEmpty);
      expect(await rig.queue.batch('b1'), isNull);
    });

    test('the_permit_is_asked_only_after_the_gate_said_yes_and_before_the_metadata', () async {
      await stage();

      expect(bridge.log, [
        'markEligible',
        'describe',
        'copyItem',
        'copyItem',
        'finish',
      ]);
    });

    test('an_account_or_generation_the_person_did_not_pick_asks_the_platform_nothing', () async {
      final share = bridge.active!;
      expect(await intake.stage(share, h2, 1), isA<StageRefused>());
      expect(await intake.stage(share, h1, 7), isA<StageRefused>());
      expect(bridge.providerCalls, 0);
      expect(bridge.log.where((l) => l == 'markEligible'), isEmpty);
    });

    test(
      'a_household_that_changed_after_the_metadata_copies_nothing',
      () async {
        bridge.onDescribe = () async =>
            reader.answer = view(accounts: const [h2]);

        final out = await stage();

        expect(out, isA<StageRefused>());
        expect(bridge.copies, isEmpty);
        expect(await rig.area.stagedBytes(), 0);
      },
    );
  });

  group('Dart owns the batch', () {
    test(
      'the_platform_writes_bytes_and_dart_writes_layout_and_manifest',
      () async {
        bridge.declared.addAll({0: 10, 1: 20});
        late Set<String> seenByNative;
        bridge.onCopy = (index, dir, name) async {
          seenByNative = Directory(dir)
              .listSync()
              .map((e) => e.uri.pathSegments.where((s) => s.isNotEmpty).last)
              .toSet();
          return null;
        };

        final out = await stage() as Staged;

        expect(seenByNative, containsAll(['lease', 'manifest.json']));
        final batch = (await rig.area.batch('b1'))!;
        expect(batch.manifest.phase, StagingPhase.unconfirmed);
        expect(
          [
            for (final i in batch.manifest.items)
              (i.id, i.size, i.part, i.mediaType),
          ],
          [
            ('s0', 10, 'single', 'image/jpeg'),
            ('s1', 20, 'single', 'image/jpeg'),
          ],
        );
        expect(out.result.staged.map((s) => s.displayName), [
          'IMG_0.jpg',
          'IMG_1.jpg',
        ]);
        expect(File('${batch.directory.path}/s1').lengthSync(), 20);
        expect(
          batch.directory
              .listSync()
              .map((e) => e.uri.pathSegments.where((s) => s.isNotEmpty).last)
              .toSet(),
          {'lease', 'manifest.json', 's0', 's1'},
          reason: 'no temporary file is left',
        );
      },
    );

    test(
      'the_bytes_really_written_are_counted_not_the_declared_size',
      () async {
        bridge.declared.addAll({0: 10, 1: 10});
        bridge.actual.addAll({0: 1000, 1: 10});

        final out = await stage() as Staged;

        expect(out.result.staged.map((s) => s.size), [1000, 10]);
        expect(await rig.area.stagedBytes(), 1010);
      },
    );

    test(
      'an_answer_that_does_not_match_the_disk_loses_the_batch_and_refunds_it',
      () async {
        final area = small();
        intake = make(area);
        bridge.items = 1;
        bridge.onCopy = (index, dir, name) async {
          File('$dir/$name').writeAsBytesSync(List.filled(50, 1));
          return const NativeCopied(5);
        };

        final out = await stage();

        expect(out, isA<StageRefused>());
        expect(area.accountDirectory.listSync(), isEmpty);
        expect(await area.stagedBytes(), 0);
        // The reservation is back: a share that needs the whole cap still fits.
        final again = await area.stageShare('x', [streamed('a', 100)]);
        expect((again as ShareStaged).staged, hasLength(1));
      },
    );

    test('an_answer_for_a_file_that_is_not_there_is_not_trusted', () async {
      bridge.items = 1;
      bridge.onCopy = (index, dir, name) async => const NativeCopied(10);

      final out = await stage();

      expect(out, isA<StageRefused>());
      expect(await rig.area.stagedBytes(), 0);
    });
  });

  group('the budget', () {
    test('the_room_is_reserved_before_the_call_and_only_the_unused_part_is_given_back', () async {
      final area = small();
      intake = make(area);
      bridge.items = 1;
      final held = Completer<void>();
      final inCopy = Completer<void>();
      bridge.onCopy = (index, dir, name) async {
        inCopy.complete();
        await held.future;
        File('$dir/$name').writeAsBytesSync(List.filled(30, 7));
        return const NativeCopied(30);
      };

      final running = stage();
      addTearDown(() async {
        // A failed expectation never leaves the copy held past the rig.
        if (!held.isCompleted) held.complete();
        await running.then<Object?>((_) => null, onError: (_) => null);
      });
      // The platform is in its copy: the room is reserved and the call recorded.
      await inCopy.future;
      expect(bridge.copies.single.capRoom, 100);
      // Everything is reserved while the platform writes: nobody else can spend it.
      expect(
        await area.stageShare('other', [streamed('x', 10)]),
        isA<ShareRefused>(),
      );

      held.complete();
      expect(await running, isA<Staged>());

      expect(await area.stagedBytes(), 30);
      final fits = await area.stageShare('later', [streamed('y', 70)]);
      expect(
        (fits as ShareStaged).staged,
        hasLength(1),
        reason: '70 given back',
      );
      expect(await area.stagedBytes(), 100);
    });

    test('concurrent_budget_users_never_over_commit', () async {
      final area = small();
      intake = make(area);
      bridge.items = 2;
      bridge.declared.addAll({0: 60, 1: 60});
      final results = await Future.wait([
        stage(),
        Future<Object>.delayed(
          const Duration(milliseconds: 5),
          () => area.stageShare('other', [streamed('x', 60)]),
        ),
      ]);

      expect(results.first, isA<Staged>());
      expect(await area.stagedBytes(), lessThanOrEqualTo(100));
    });

    test('the_second_item_gets_what_the_first_left', () async {
      final area = small(maxBytes: 50);
      intake = make(area);
      bridge.declared.addAll({0: 10, 1: 10});
      bridge.actual.addAll({0: 30, 1: 30});

      final out = await stage() as Staged;

      expect(bridge.copies.map((c) => c.capRoom), [50, 20]);
      expect(out.result.staged.map((s) => s.id), ['s0']);
      expect(out.result.refused, {'s1': StagingRefusal.cap});
      expect(await area.stagedBytes(), 30);
    });

    test('a_declared_size_that_cannot_fit_is_refused_without_a_call', () async {
      final area = small(maxBytes: 50);
      intake = make(area);
      bridge.declared.addAll({0: 500, 1: 10});

      final out = await stage() as Staged;

      expect(out.result.refused, {'s0': StagingRefusal.cap});
      expect(bridge.copies.map((c) => c.index), [1]);
    });

    test(
      'an_unreadable_item_is_refused_alone_and_gives_its_room_back',
      () async {
        bridge.onCopy = (index, dir, name) async =>
            index == 0 ? const NativeUnreadable('denied') : null;

        final out = await stage() as Staged;

        expect(out.result.refused, {'s0': StagingRefusal.unreadable});
        expect(out.result.staged.map((s) => s.id), ['s1']);
        expect(await rig.area.stagedBytes(), 10);
      },
    );
  });

  group('what the platform answers is checked', () {
    test('a_link_in_place_of_the_file_is_not_trusted', () async {
      bridge.items = 1;
      bridge.onCopy = (index, dir, name) async {
        final target = File('$dir/target')
          ..writeAsBytesSync(List.filled(10, 1));
        Link('$dir/$name').createSync(target.path);
        return const NativeCopied(10);
      };

      final out = await stage();

      expect(out, isA<StageRefused>());
      expect(rig.area.accountDirectory.listSync(), isEmpty);
    });

    test('a_file_bigger_than_the_room_given_is_not_trusted', () async {
      final area = small();
      intake = make(area);
      bridge.items = 1;
      bridge.onCopy = (index, dir, name) async {
        File('$dir/$name').writeAsBytesSync(List.filled(500, 1));
        return const NativeCopied(500);
      };

      final out = await stage();

      expect(out, isA<StageRefused>());
      expect(area.accountDirectory.listSync(), isEmpty);
    });

    test('a_lost_batch_gives_back_exactly_what_it_held_and_what_it_had_finished', () async {
      final area = small(maxBytes: 1000);
      intake = make(area);
      // Another share is mid-copy, so the ledger is not re-read from the disk.
      final hold = Completer<void>();
      final taken = Completer<void>();
      final other = area.stageShare('hold', [
        IncomingItem(
          id: 'h',
          displayName: 'h',
          mediaType: 'image/jpeg',
          part: 'single',
          size: 10,
          open: () async* {
            yield List<int>.filled(10, 1);
            // Resumed only once the copy took the chunk and charged its 10 bytes.
            taken.complete();
            await hold.future;
          },
        ),
      ]);
      addTearDown(() async {
        if (!hold.isCompleted) hold.complete();
        await other.then<Object?>((_) => null, onError: (_) => null);
      });
      await taken.future;

      bridge.onCopy = (index, dir, name) async {
        if (index == 1) throw const PlatformCopyFailed('write_failed');
        return null;
      };
      expect(await stage(), isA<StageRefused>());
      bridge.onCopy = null;
      bridge.active = const NativeShare(shareId: 2, itemCount: 2);
      expect(await stage(), isA<Staged>());

      // The failed call (item 0 finished, item 1 reserved) and the next one saw the same room.
      final first = bridge.copies[0];
      final afterLoss = bridge.copies[2];
      expect(first.capRoom, 990, reason: 'the other share holds its 10 bytes');
      expect(afterLoss.capRoom, first.capRoom);
      expect(afterLoss.spaceRoom, first.spaceRoom);
      hold.complete();
      await other;
    });

    test(
      'the_free_space_is_handed_over_and_judged_apart_from_the_cap',
      () async {
        rig.stagingWorld.free = 30;
        final area = small();
        intake = make(area);
        bridge.declared.addAll({0: 10, 1: -1});
        bridge.actual.addAll({0: 30, 1: 10});

        final out = await stage() as Staged;

        expect(bridge.copies.map((c) => c.spaceRoom), [30]);
        expect(out.result.refused, {'s1': StagingRefusal.noSpace});
      },
    );

    test(
      'a_cap_that_is_used_up_refuses_an_unsized_item_without_a_call',
      () async {
        final area = small(maxBytes: 30);
        intake = make(area);
        bridge.declared.addAll({0: 10, 1: -1});
        bridge.actual.addAll({0: 30, 1: 10});

        final out = await stage() as Staged;

        expect(bridge.copies, hasLength(1));
        expect(out.result.refused, {'s1': StagingRefusal.cap});
      },
    );

    test('what_the_platform_stops_at_decides_cap_or_space', () async {
      bridge.onCopy = (index, dir, name) async =>
          NativeBudgetStop(index == 0 ? 'no_space' : 'cap');

      final out = await stage() as Staged;

      expect(out.result.refused, {
        's0': StagingRefusal.noSpace,
        's1': StagingRefusal.cap,
      });
      expect(out.result.staged, isEmpty);
    });

    test(
      'a_fence_after_the_last_item_gives_back_exactly_what_the_batch_held',
      () async {
        final area = small(maxBytes: 1000);
        intake = make(area);
        final hold = Completer<void>();
        final taken = Completer<void>();
        final other = area.stageShare('hold', [
          IncomingItem(
            id: 'h',
            displayName: 'h',
            mediaType: 'image/jpeg',
            part: 'single',
            size: 10,
            open: () async* {
              yield List<int>.filled(10, 1);
              // Resumed only once the copy took the chunk and charged its 10 bytes.
              taken.complete();
              await hold.future;
            },
          ),
        ]);
        addTearDown(() async {
          if (!hold.isCompleted) hold.complete();
          await other.then<Object?>((_) => null, onError: (_) => null);
        });
        await taken.future;
        Future<int> room() async {
          var seen = -1;
          await area.stageCopied(
            'probe${batches++}',
            const [
              PlatformItem(
                id: 'p',
                displayName: 'p',
                mediaType: 'image/jpeg',
                part: 'single',
                size: -1,
              ),
            ],
            (call) async {
              seen = call.capRoom;
              return const PlatformSkipped(StagingRefusal.unreadable);
            },
          );
          return seen;
        }

        final before = await room();
        expect(before, 990, reason: 'the held 10 bytes are charged: 1000 - 10');
        // The share is fenced once its last item is in, before the manifest is written.
        bridge.onCopy = (index, dir, name) async {
          if (index == 1) rig.queue.closeForSignOut();
          return null;
        };
        expect(await stage(), isA<StageRefused>());

        expect(await room(), before);
        hold.complete();
        await other;
      },
    );

    test('every_finished_item_touches_the_lease', () async {
      bridge.items = 1;
      bridge.onCopy = (index, dir, name) async {
        rig.stagingWorld.advance(const Duration(minutes: 10));
        return null;
      };

      final out = await stage() as Staged;

      final lease = File(
        '${(await rig.area.batch(out.share.batchId))!.directory.path}/lease',
      ).readAsStringSync();
      expect(
        int.parse(lease),
        rig.stagingWorld.now.toUtc().millisecondsSinceEpoch,
      );
    });
  });

  group('failures', () {
    test(
      'a_cancel_mid_copy_stages_nothing_and_removes_the_finished_items',
      () async {
        bridge.onCopy = (index, dir, name) async =>
            index == 1 ? const NativeCancelled() : null;

        final out = await stage();

        expect(
          out,
          isA<StageRefused>().having(
            (o) => o.reason,
            'reason',
            Ineligible.shareEnded,
          ),
        );
        expect(rig.area.accountDirectory.listSync(), isEmpty);
        expect(await rig.area.stagedBytes(), 0);
      },
    );

    test('the_fence_is_asked_before_each_native_call', () async {
      bridge.onCopy = (index, dir, name) async {
        rig.queue.closeForSignOut();
        return null;
      };

      final out = await stage();

      expect(out, isA<StageRefused>());
      expect(
        bridge.copies,
        hasLength(1),
        reason: 'the second call was never made',
      );
      expect(rig.area.accountDirectory.listSync(), isEmpty);
    });

    test('a_write_failure_loses_the_batch_and_is_unavailable', () async {
      bridge.onCopy = (index, dir, name) async =>
          index == 1 ? throw const PlatformCopyFailed('write_failed') : null;

      final out = await stage();

      expect(
        out,
        isA<StageRefused>().having(
          (o) => o.reason,
          'reason',
          Ineligible.unavailable,
        ),
      );
      expect(rig.area.accountDirectory.listSync(), isEmpty);
      expect(await rig.area.stagedBytes(), 0);
    });

    test('a_refusal_by_the_platform_is_a_failure_not_a_bad_file', () async {
      bridge.onCopy = (index, dir, name) async =>
          const NativeRefused('name_taken');

      final out = await stage();

      expect(out, isA<StageRefused>());
      expect(rig.area.accountDirectory.listSync(), isEmpty);
    });

    test(
      'an_unexpected_error_cancels_then_finishes_the_share_and_is_rethrown',
      () async {
        bridge.onCopy = (index, dir, name) async => throw StateError('boom');

        await expectLater(stage(), throwsStateError);

        expect(bridge.log.sublist(bridge.log.length - 2), ['cancel', 'finish']);
        expect(rig.area.accountDirectory.listSync(), isEmpty);
      },
    );

    test(
      'the_share_is_finished_after_a_success_and_the_next_one_promoted',
      () async {
        bridge.waiting.add(const NativeShare(shareId: 2, itemCount: 1));

        await stage();

        expect(bridge.log.last, 'finish');
        expect((await bridge.activeShare())!.shareId, 2);
        expect(
          bridge.providerCalls,
          3,
          reason: 'the second share was not opened',
        );
      },
    );

    test('progress_keeps_the_lease_alive_during_a_long_copy', () async {
      bridge.items = 1;
      String? lease;
      bridge.onCopy = (index, dir, name) async {
        rig.stagingWorld.advance(const Duration(minutes: 10));
        // The heartbeat's own write is the boundary: the lease file is read
        // only once the write the progress event caused has ended.
        final written = Completer<void>();
        rig.area.onStep = (step) async {
          if (step == 'leased' && !written.isCompleted) written.complete();
        };
        bridge.controller.add(CopyProgress(1, index, 100));
        await written.future;
        lease = File('$dir/lease').readAsStringSync();
        return null;
      };

      await stage();

      expect(
        int.parse(lease!),
        rig.stagingWorld.now.toUtc().millisecondsSinceEpoch,
      );
    });

    test(
      'a_partial_file_that_cannot_be_removed_keeps_its_bytes_on_the_ledger',
      () async {
        if (isRoot()) return;
        final area = small();
        intake = make(area);
        bridge.items = 1;
        Directory? locked;
        bridge.onCopy = (index, dir, name) async {
          File('$dir/$name.tmp').writeAsBytesSync(List.filled(20, 1));
          locked = Directory(dir);
          lock(dir);
          throw const PlatformCopyFailed('cleanup_failed');
        };
        addTearDown(() => locked == null ? null : unlock(locked!.path));

        final out = await stage();

        expect(
          out,
          isA<StageRefused>().having(
            (o) => o.reason,
            'reason',
            Ineligible.unavailable,
          ),
        );
        // The next call reads the disk and still counts what could not be removed.
        bridge.onCopy = null;
        bridge.items = 1;
        bridge.declared[0] = 90;
        bridge.eligible = false;
        bridge.active = const NativeShare(shareId: 3, itemCount: 1);
        final again = await stage() as Staged;
        expect(again.result.refused, {'s0': StagingRefusal.cap});
        expect(await area.stagedBytes(), 20);
        // Once it is removed the room is free again.
        unlock(locked!.path);
        locked!.deleteSync(recursive: true);
        expect(await area.stagedBytes(), 0);
      },
    );
  });

  group('the hand-off to the queue', () {
    test(
      'confirm_adopts_into_the_queue_for_the_household_it_was_staged_for',
      () async {
        final share = (await stage() as Staged).share;

        final decision = await intake.confirm(share);

        expect(decision.confirmed, isA<Confirmed>());
        expect(decision.adoption, Adoption.adopted);
        expect(await rig.queue.batch(share.batchId), isNotNull);
        final batch = (await rig.area.batch(share.batchId))!;
        expect(batch.manifest.phase, StagingPhase.adopted);
      },
    );

    test('a_refused_confirmation_adopts_nothing', () async {
      final share = (await stage() as Staged).share;
      reader.answer = view(accounts: const [h2]);

      final decision = await intake.confirm(share);

      expect(decision.confirmed, isA<ConfirmRefused>());
      expect(decision.adoption, isNull);
      expect(await rig.queue.batch(share.batchId), isNull);
      expect(
        await rig.area.stagedBytes(),
        0,
        reason: 'unconfirmed bytes deleted',
      );
    });

    group('after a restart', () {
      late Directory dir;
      late File file;
      late Rig old;

      setUp(() async {
        await rig.dispose();
        dir = Directory.systemTemp.createTempSync('stube-intake-');
        file = File('${dir.path}/queue.db');
        old = await Rig.open(executor: NativeDatabase(file));
        rig = old;
        intake = make(old.area);
      });
      tearDown(() => dir.deleteSync(recursive: true));

      test('handoff_survives_process_death_after_confirm', () async {
        final share = (await stage() as Staged).share;
        expect(await gate.confirm(share), isA<Confirmed>());
        // The process dies here: confirmed on disk, not yet in the queue.
        await old.dispose();
        final fresh = await Rig.open(
          executor: NativeDatabase(file),
          restartOf: old,
        );
        addTearDown(fresh.dispose);
        final freshGate = ShareGate(
          read: reader.call,
          area: fresh.area,
          queue: fresh.queue,
        );
        final restarted = ShareIntake(gate: freshGate, bridge: FakeBridge());

        expect(await fresh.queue.batch(share.batchId), isNull);
        final resumed = await restarted.resume(fresh.queue);

        expect(resumed, {share.batchId: Adoption.adopted});
        expect(await fresh.queue.batch(share.batchId), isNotNull);
        expect(
          await restarted.resume(fresh.queue),
          isEmpty,
          reason: 'adopted once',
        );
      });

      test('an_unconfirmed_batch_is_not_adopted_by_a_restart', () async {
        final share = (await stage() as Staged).share;
        await old.dispose();
        final fresh = await Rig.open(
          executor: NativeDatabase(file),
          restartOf: old,
        );
        addTearDown(fresh.dispose);
        final restarted = ShareIntake(
          gate: ShareGate(
            read: reader.call,
            area: fresh.area,
            queue: fresh.queue,
          ),
          bridge: FakeBridge(),
        );

        expect(await restarted.resume(fresh.queue), isEmpty);
        expect(await fresh.queue.batch(share.batchId), isNull);
      });
    });
  });
}
