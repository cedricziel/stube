// A pending Continue offered again after a restart (mobile-apps 17.2). The saved record is the
// real one, written by the real registration and read by the real reader; the session, household
// and timing are injected. The screen confirms or leaves and nothing else: it registers, binds,
// starts and deletes nothing, and leaving keeps the record pending, byte for byte.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/existing_device_folders.dart';
import 'package:photos/backup/pending_continue.dart';
import 'package:photos/photos_pending_continue.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/support/pending_continue_fixture.dart';
import 'support/app_fixture.dart';

final _confirm = find.byKey(const ValueKey('photos-pending-continue-confirm'));
final _leave = find.byKey(const ValueKey('photos-pending-continue-leave'));
final _retry = find.byKey(const ValueKey('photos-pending-continue-retry'));

void main() {
  late PendingContinueFixture f;
  late List<PendingContinueConfirmation> confirmed;
  late int left;
  late int nothing;
  late int reads;
  late int householdAsks;
  Completer<void>? householdGate;
  late bool current;
  String? household = fixtureHousehold;
  var scope = AccountScope(server: 'x', account: 'y');
  var session = Object();
  Future<PendingContinueRead> Function()? read;

  late WidgetTester t;

  /// Real file reads and writes need the real event loop, which a widget test's fake clock
  /// does not give.
  Future<PendingContinueRead> readNow() async =>
      (await t.runAsync(() => readPendingContinue(f.durable, f.scope)))!;

  Future<void> prep(
    ExistingDeviceFolder folder, {
    BackupPolicy policy = const BackupPolicy(),
    DateTime? since,
  }) async {
    await t.runAsync(
      () => f.prepareContinue(folder, policy: policy, since: since),
    );
  }

  Future<void> newDevice() async {
    await t.runAsync(f.registerNewDevice);
  }

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 40; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 4)),
      );
      await tester.pump();
    }
  }

  Future<PendingContinueRead> realRead() {
    reads++;
    return readPendingContinue(f.durable, f.scope);
  }

  Widget screen() => MaterialApp(
    theme: StubeTheme.light(),
    home: Scaffold(
      body: PhotosPendingContinue(
        scope: scope,
        session: session,
        read: () => (read ?? realRead)(),
        currentHousehold: () async {
          householdAsks++;
          await householdGate?.future;
          return household;
        },
        isCurrent: () => current,
        onConfirmed: confirmed.add,
        onLeave: () => left++,
        onNothing: () => nothing++,
      ),
    ),
  );

  Future<void> open(WidgetTester tester) async {
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(screen());
    // The screen reads files before it shows anything, which on a loaded machine can outlast
    // [settle]; a test that goes on too early taps a button that is not there yet, or changes
    // what the first read sees.
    await settleOrFail(
      tester,
      done: () => find.byType(StubeLoading).evaluate().isEmpty,
      what: 'the saved setup to be read',
    );
    await settle(tester);
  }

  late ExistingDeviceFolder anna;

  setUp(() async {
    f = await fixtureForTest();
    scope = f.scope;
    session = Object();
    confirmed = [];
    left = 0;
    nothing = 0;
    reads = 0;
    householdAsks = 0;
    householdGate = null;
    current = true;
    household = fixtureHousehold;
    read = null;
    anna = f.folder('Anna');
  });

  group('a saved pending Continue is shown to be confirmed again', () {
    testWidgets('it_shows_the_exact_folder_name_id_choices_and_start_day', (
      tester,
    ) async {
      t = tester;
      await prep(
        anna,
        policy: const BackupPolicy(
          cellular: CellularUse.photosAndVideos,
          pauseOnBatterySaver: false,
          onlyWhileCharging: true,
          includeVideos: false,
        ),
        since: DateTime(2026, 2, 3),
      );

      await open(tester);

      expect(find.text('Photos/Anna'), findsOneWidget);
      expect(find.textContaining(anna.id), findsNothing);
      expect(
        find.text('Network: Wi-Fi and mobile data for photos and videos'),
        findsOneWidget,
      );
      expect(find.text('Pause when Battery Saver is on: no'), findsOneWidget);
      expect(find.text('Only while charging: yes'), findsOneWidget);
      expect(find.text('Videos: left out'), findsOneWidget);
      expect(find.text('Back up from: 3 Feb 2026'), findsOneWidget);
      expect(_confirm, findsOneWidget);
      expect(_leave, findsOneWidget);
      expect(confirmed, isEmpty);
      expect(left + nothing, 0);
    });

    testWidgets('all_time_is_said_when_there_is_no_start_day', (tester) async {
      t = tester;
      await prep(anna);

      await open(tester);

      expect(find.text('Back up from: all time'), findsOneWidget);
      expect(find.text('Network: Wi-Fi only'), findsOneWidget);
    });

    testWidgets('confirming_hands_back_the_exact_saved_choice_once', (
      tester,
    ) async {
      t = tester;
      await prep(
        anna,
        policy: const BackupPolicy(onlyWhileCharging: true),
        since: DateTime(2026, 2, 3),
      );
      final before = f.record;
      await open(tester);

      await tester.tap(_confirm);
      await settle(tester);

      expect(confirmed, hasLength(1));
      final c = confirmed.single;
      expect(c.scope, f.scope);
      expect(c.folder.id, anna.id);
      expect(c.folder.name, 'Anna');
      expect(c.choice.deviceName, 'Anna');
      expect(c.choice.policy.onlyWhileCharging, isTrue);
      expect(c.choice.since, DateTime(2026, 2, 3));
      expect(c.household, fixtureHousehold);
      expect(left + nothing, 0);
      expect(f.record, before);
    });

    testWidgets('nothing_is_registered_bound_or_deleted_by_confirming', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      final before = f.record;
      final names = f.durable.listSync().map((e) => e.path).toList()..sort();
      await open(tester);

      await tester.tap(_confirm);
      await settle(tester);

      expect(f.record, before);
      expect(f.durable.listSync().map((e) => e.path).toList()..sort(), names);
    });

    testWidgets('leaving_keeps_the_record_pending_byte_for_byte', (
      tester,
    ) async {
      t = tester;
      await prep(anna, since: DateTime(2026, 2, 3));
      final before = f.record;
      await open(tester);

      await tester.tap(_leave);
      await settle(tester);

      expect(left, 1);
      expect(confirmed, isEmpty);
      expect(f.record, before);
      expect(await readNow(), isA<PendingContinueFound>());
    });

    testWidgets('there_is_no_new_device_or_other_folder_way_out', (
      tester,
    ) async {
      t = tester;
      await prep(anna);

      await open(tester);

      expect(find.textContaining('new device'), findsNothing);
      expect(find.textContaining('another folder'), findsNothing);
      expect(find.byType(FilledButton), findsOneWidget);
    });
  });

  group('nothing pending shows nothing', () {
    testWidgets('no_record', (tester) async {
      t = tester;
      await open(tester);

      expect(nothing, 1);
      expect(_confirm, findsNothing);
      expect(_leave, findsNothing);
      expect(find.byType(StubeActionPage), findsNothing);
    });

    testWidgets('a_finished_continue', (tester) async {
      t = tester;
      await prep(anna);
      f.rewrite((json) => json['state'] = 'complete');
      final before = f.record;

      await open(tester);

      expect(nothing, 1);
      expect(_confirm, findsNothing);
      expect(f.record, before);
    });

    testWidgets('a_new_device_record', (tester) async {
      t = tester;
      await newDevice();

      await open(tester);

      expect(nothing, 1);
      expect(_confirm, findsNothing);
    });
  });

  group('an unreadable record', () {
    testWidgets('is_told_never_offered_and_left_untouched', (tester) async {
      t = tester;
      await prep(anna);
      f.setupFile.writeAsStringSync('not json');

      await open(tester);

      expect(find.textContaining('could not be read'), findsOneWidget);
      expect(_confirm, findsNothing);
      expect(nothing, 0);
      expect(f.record, 'not json');
    });

    testWidgets('a_thrown_read_is_unreadable_too', (tester) async {
      t = tester;
      read = () async => throw StateError('disk');

      await open(tester);

      expect(find.textContaining('could not be read'), findsOneWidget);
      expect(_confirm, findsNothing);
    });

    testWidgets('trying_again_reads_it_once_more', (tester) async {
      t = tester;
      await prep(anna);
      final good = f.record;
      f.setupFile.writeAsStringSync('not json');
      await open(tester);
      f.setupFile.writeAsStringSync(good);

      await tester.tap(_retry);
      await settle(tester);

      expect(_confirm, findsOneWidget);
      expect(find.text('Photos/Anna'), findsOneWidget);
    });

    testWidgets('leaving_is_still_possible', (tester) async {
      t = tester;
      f.durable.createSync(recursive: true);
      f.setupFile.writeAsStringSync('not json');
      await open(tester);

      await tester.tap(_leave);
      await tester.pump();

      expect(left, 1);
      expect(f.record, 'not json');
    });
  });

  group('the household and session are checked before anything is shown', () {
    testWidgets('another_household_is_not_offered', (tester) async {
      t = tester;
      await prep(anna);
      household = 'stube:core:household:other';

      await open(tester);

      expect(_confirm, findsNothing);
      expect(find.textContaining('another household'), findsOneWidget);
      expect(find.text('Photos/Anna'), findsNothing);
    });

    testWidgets('an_unknown_or_blank_household_is_not_offered', (tester) async {
      t = tester;
      await prep(anna);
      for (final unknown in <String?>[null, '', '  ']) {
        household = unknown;
        await tester.pumpWidget(const SizedBox());
        await open(tester);

        expect(_confirm, findsNothing, reason: 'household $unknown');
        expect(find.textContaining('could not be told'), findsOneWidget);
      }
    });

    testWidgets('a_household_lookup_that_throws_is_not_offered', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      tester.view.physicalSize = const Size(800, 2400);
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: PhotosPendingContinue(
            scope: f.scope,
            session: session,
            read: realRead,
            currentHousehold: () async => throw StateError('offline'),
            isCurrent: () => true,
            onConfirmed: confirmed.add,
            onLeave: () => left++,
            onNothing: () => nothing++,
          ),
        ),
      );
      await settle(tester);

      expect(_confirm, findsNothing);
      expect(find.textContaining('could not be told'), findsOneWidget);
    });

    testWidgets('a_session_that_is_no_longer_current_is_not_offered', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      current = false;

      await open(tester);

      expect(_confirm, findsNothing);
      expect(find.text('Photos/Anna'), findsNothing);
      expect(confirmed, isEmpty);
    });
  });

  group('stale answers are dropped', () {
    testWidgets('a_replaced_session_starts_over_and_ignores_the_old_read', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      final held = <Completer<PendingContinueRead>>[];
      read = () {
        final reply = Completer<PendingContinueRead>();
        held.add(reply);
        return reply.future;
      };
      tester.view.physicalSize = const Size(800, 2400);
      addTearDown(tester.view.reset);
      await tester.pumpWidget(screen());
      await tester.pump();
      final real = await readNow();

      session = Object();
      await tester.pumpWidget(screen());
      await tester.pump();
      expect(held, hasLength(2));
      held.first.complete(real);
      await settle(tester);
      expect(_confirm, findsNothing);
      held.last.complete(real);
      await settle(tester);

      expect(_confirm, findsOneWidget);
    });

    testWidgets('a_late_nothing_pending_from_an_old_session_is_ignored', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      final held = <Completer<PendingContinueRead>>[];
      read = () {
        final reply = Completer<PendingContinueRead>();
        held.add(reply);
        return reply.future;
      };
      tester.view.physicalSize = const Size(800, 2400);
      addTearDown(tester.view.reset);
      await tester.pumpWidget(screen());
      await tester.pump();
      final real = await readNow();

      session = Object();
      await tester.pumpWidget(screen());
      await tester.pump();
      held.first.complete(const NoPendingContinue());
      await settle(tester);
      held.last.complete(real);
      await settle(tester);

      expect(nothing, 0);
      expect(_confirm, findsOneWidget);
    });

    testWidgets('a_late_unreadable_from_an_old_session_is_ignored', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      final held = <Completer<PendingContinueRead>>[];
      read = () {
        final reply = Completer<PendingContinueRead>();
        held.add(reply);
        return reply.future;
      };
      tester.view.physicalSize = const Size(800, 2400);
      addTearDown(tester.view.reset);
      await tester.pumpWidget(screen());
      await tester.pump();
      final real = await readNow();

      session = Object();
      await tester.pumpWidget(screen());
      await tester.pump();
      held.first.complete(const PendingContinueUnreadable());
      await settle(tester);
      expect(find.textContaining('could not be read'), findsNothing);
      held.last.complete(real);
      await settle(tester);

      expect(_confirm, findsOneWidget);
    });

    testWidgets('a_replaced_scope_starts_over', (tester) async {
      t = tester;
      await prep(anna);
      await open(tester);
      expect(_confirm, findsOneWidget);
      final asked = reads;

      scope = AccountScope(server: f.scope.server, account: 'someone-else');
      await tester.pumpWidget(screen());
      await settle(tester);

      expect(reads, asked + 1);
    });

    testWidgets('a_session_replaced_while_confirming_hands_nothing_back', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      await open(tester);
      final held = Completer<PendingContinueRead>();
      read = () => held.future;

      await tester.tap(_confirm);
      await tester.pump();
      session = Object();
      await tester.pumpWidget(screen());
      held.complete(await readNow());
      await settle(tester);

      expect(confirmed, isEmpty);
    });

    testWidgets('leaving_while_confirming_hands_nothing_back', (tester) async {
      t = tester;
      await prep(anna);
      await open(tester);
      final held = Completer<PendingContinueRead>();
      read = () => held.future;

      await tester.tap(_confirm);
      await tester.pump();
      await tester.tap(_leave);
      await tester.pump();
      held.complete(await readNow());
      await settle(tester);

      expect(left, 1);
      expect(confirmed, isEmpty);
    });
  });

  group(
    'the saved record is checked again before the choice is handed back',
    () {
      Future<void> refused(WidgetTester tester) async {
        await tester.tap(_confirm);
        await settle(tester);
        expect(confirmed, isEmpty);
        expect(find.textContaining('changed while'), findsOneWidget);
      }

      testWidgets('a_changed_policy', (tester) async {
        t = tester;
        await prep(anna);
        await open(tester);
        f.rewrite((json) {
          final policy = Map<String, Object?>.of(
            json['policy']! as Map<String, Object?>,
          );
          policy['onlyWhileCharging'] = true;
          json['policy'] = policy;
        });

        await refused(tester);
      });

      testWidgets('a_changed_start_day', (tester) async {
        t = tester;
        await prep(anna, since: DateTime(2026, 2, 3));
        await open(tester);
        f.rewrite(
          (json) => json['since'] = DateTime(2026, 2, 4).millisecondsSinceEpoch,
        );

        await refused(tester);
      });

      testWidgets('the_same_name_but_another_folder_id', (tester) async {
        t = tester;
        await prep(anna);
        await open(tester);
        final other = f.folder('Anna');
        expect(other.id, isNot(anna.id));
        f.rewrite((json) => json['continueFolderId'] = other.id);

        await refused(tester);
      });

      testWidgets('another_name_with_the_same_id', (tester) async {
        t = tester;
        await prep(anna);
        await open(tester);
        f.rewrite((json) {
          json['continueFolderName'] = 'Anne';
          json['deviceName'] = 'Anne';
        });

        await refused(tester);
      });

      testWidgets('a_record_finished_in_the_meantime', (tester) async {
        t = tester;
        await prep(anna);
        await open(tester);
        f.rewrite((json) => json['state'] = 'complete');

        await refused(tester);
      });

      testWidgets('a_record_gone_in_the_meantime', (tester) async {
        t = tester;
        await prep(anna);
        await open(tester);
        f.setupFile.deleteSync();

        await refused(tester);
      });

      testWidgets('a_record_replaced_by_another_household', (tester) async {
        t = tester;
        await prep(anna);
        await open(tester);
        f.rewrite((json) => json['household'] = 'stube:core:household:other');

        await refused(tester);
      });

      testWidgets('a_household_that_changed_in_the_meantime', (tester) async {
        t = tester;
        await prep(anna);
        await open(tester);
        household = 'stube:core:household:other';

        await tester.tap(_confirm);
        await settle(tester);

        expect(confirmed, isEmpty);
        expect(find.textContaining('another household'), findsOneWidget);
      });

      testWidgets('a_session_that_ended_in_the_meantime', (tester) async {
        t = tester;
        await prep(anna);
        await open(tester);
        current = false;

        await tester.tap(_confirm);
        await settle(tester);

        expect(confirmed, isEmpty);
        expect(find.textContaining('account changed'), findsOneWidget);
      });

      testWidgets('after_a_refusal_trying_again_shows_what_is_saved_now', (
        tester,
      ) async {
        t = tester;
        await prep(anna);
        await open(tester);
        f.rewrite((json) {
          final policy = Map<String, Object?>.of(
            json['policy']! as Map<String, Object?>,
          );
          policy['onlyWhileCharging'] = true;
          json['policy'] = policy;
        });
        await refused(tester);

        await tester.tap(_retry);
        await settle(tester);

        expect(find.text('Only while charging: yes'), findsOneWidget);
        await tester.tap(_confirm);
        await settle(tester);
        expect(confirmed, hasLength(1));
        expect(confirmed.single.choice.policy.onlyWhileCharging, isTrue);
      });
    },
  );

  group('double taps', () {
    testWidgets('a_second_press_while_checking_does_nothing', (tester) async {
      t = tester;
      await prep(anna);
      await open(tester);
      final held = Completer<PendingContinueRead>();
      var asked = 0;
      read = () {
        asked++;
        return held.future;
      };

      await tester.tap(_confirm);
      await tester.tap(_confirm, warnIfMissed: false);
      await tester.pump();
      held.complete(await readNow());
      await settle(tester);

      expect(asked, 1);
      expect(confirmed, hasLength(1));
    });

    testWidgets('a_press_after_confirming_hands_nothing_back_again', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      await open(tester);

      await tester.tap(_confirm);
      await settle(tester);
      await tester.tap(_confirm, warnIfMissed: false);
      await settle(tester);
      await tester.tap(_leave, warnIfMissed: false);
      await settle(tester);

      expect(confirmed, hasLength(1));
      expect(left, 0);
    });

    testWidgets('leaving_twice_leaves_once', (tester) async {
      t = tester;
      await prep(anna);
      await open(tester);

      await tester.tap(_leave);
      await tester.tap(_leave, warnIfMissed: false);
      await settle(tester);

      expect(left, 1);
    });
  });

  group('a held read is guarded the moment it answers', () {
    late List<Completer<PendingContinueRead>> held;

    Future<void> openHeld(WidgetTester tester) async {
      held = [];
      read = () {
        final reply = Completer<PendingContinueRead>();
        held.add(reply);
        return reply.future;
      };
      tester.view.physicalSize = const Size(800, 2400);
      addTearDown(tester.view.reset);
      await tester.pumpWidget(screen());
      await tester.pump();
    }

    Future<void> confirmHeld(WidgetTester tester) async {
      held.first.complete(await readNow());
      await settle(tester);
      read = () {
        final reply = Completer<PendingContinueRead>();
        held.add(reply);
        return reply.future;
      };
      householdAsks = 0;
      await tester.tap(_confirm);
      await tester.pump();
      expect(held, hasLength(2));
    }

    testWidgets('a_none_answer_after_the_session_stopped_being_current', (
      tester,
    ) async {
      t = tester;
      await openHeld(tester);

      current = false;
      held.single.complete(const NoPendingContinue());
      await settle(tester);

      expect(nothing, 0);
      expect(householdAsks, 0);
      expect(find.textContaining('account changed'), findsOneWidget);
    });

    testWidgets('a_found_answer_after_the_session_stopped_being_current', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      await openHeld(tester);
      final real = await readNow();

      current = false;
      held.single.complete(real);
      await settle(tester);

      expect(householdAsks, 0);
      expect(_confirm, findsNothing);
      expect(find.textContaining('account changed'), findsOneWidget);
    });

    testWidgets(
      'an_unreadable_answer_after_the_session_stopped_being_current',
      (tester) async {
        t = tester;
        await openHeld(tester);

        current = false;
        held.single.complete(const PendingContinueUnreadable());
        await settle(tester);

        expect(find.textContaining('account changed'), findsOneWidget);
        expect(find.textContaining('could not be read'), findsNothing);
      },
    );

    testWidgets('leaving_while_the_first_read_is_out_calls_nothing_more', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      await openHeld(tester);
      final real = await readNow();

      await tester.tap(_leave);
      await tester.pump();
      held.single.complete(real);
      await settle(tester);

      expect(left, 1);
      expect(nothing, 0);
      expect(householdAsks, 0);
      expect(confirmed, isEmpty);
    });

    testWidgets('disposal_while_the_first_read_is_out_calls_nothing_more', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      await openHeld(tester);
      final real = await readNow();

      await tester.pumpWidget(const SizedBox());
      held.single.complete(real);
      await settle(tester);

      expect(nothing + left, 0);
      expect(householdAsks, 0);
      expect(confirmed, isEmpty);
    });

    testWidgets('a_none_answer_from_a_swapped_session_does_not_advance', (
      tester,
    ) async {
      t = tester;
      await openHeld(tester);

      session = Object();
      await tester.pumpWidget(screen());
      await tester.pump();
      held.first.complete(const NoPendingContinue());
      await settle(tester);

      expect(nothing, 0);
      expect(householdAsks, 0);
    });

    testWidgets('leaving_while_the_confirm_read_is_out_asks_no_household', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      await openHeld(tester);
      await confirmHeld(tester);

      await tester.tap(_leave);
      await tester.pump();
      held.last.complete(await readNow());
      await settle(tester);

      expect(householdAsks, 0);
      expect(confirmed, isEmpty);
      expect(left, 1);
    });

    testWidgets('disposal_while_the_confirm_read_is_out_asks_no_household', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      await openHeld(tester);
      await confirmHeld(tester);

      await tester.pumpWidget(const SizedBox());
      held.last.complete(await readNow());
      await settle(tester);

      expect(householdAsks, 0);
      expect(confirmed, isEmpty);
    });

    testWidgets('a_swapped_session_while_the_confirm_read_is_out', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      await openHeld(tester);
      await confirmHeld(tester);

      session = Object();
      await tester.pumpWidget(screen());
      await tester.pump();
      held[1].complete(await readNow());
      await settle(tester);

      expect(householdAsks, 0);
      expect(confirmed, isEmpty);
    });

    testWidgets('the_session_not_current_while_the_confirm_read_is_out', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      await openHeld(tester);
      await confirmHeld(tester);

      current = false;
      held.last.complete(await readNow());
      await settle(tester);

      expect(householdAsks, 0);
      expect(confirmed, isEmpty);
      expect(find.textContaining('account changed'), findsOneWidget);
    });
  });

  group('a refusal at confirm says what it found', () {
    testWidgets('an_unreadable_record_is_said_to_be_unreadable', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      await open(tester);
      f.setupFile.writeAsStringSync('not json');

      await tester.tap(_confirm);
      await settle(tester);

      expect(find.textContaining('could not be read'), findsOneWidget);
      expect(find.textContaining('changed while'), findsNothing);
      expect(confirmed, isEmpty);
      expect(f.record, 'not json');
    });

    testWidgets('an_unknown_household_is_said_to_be_unknown', (tester) async {
      t = tester;
      await prep(anna);
      await open(tester);
      household = null;

      await tester.tap(_confirm);
      await settle(tester);

      expect(find.textContaining('could not be told'), findsOneWidget);
      expect(find.textContaining('another household'), findsNothing);
      expect(confirmed, isEmpty);
    });

    testWidgets('a_blank_household_is_said_to_be_unknown', (tester) async {
      t = tester;
      await prep(anna);
      await open(tester);
      household = '  ';

      await tester.tap(_confirm);
      await settle(tester);

      expect(find.textContaining('could not be told'), findsOneWidget);
      expect(confirmed, isEmpty);
    });

    testWidgets('a_different_household_is_still_said_to_be_another', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      await open(tester);
      household = 'stube:core:household:other';

      await tester.tap(_confirm);
      await settle(tester);

      expect(find.textContaining('another household'), findsOneWidget);
      expect(confirmed, isEmpty);
    });

    testWidgets('a_changed_record_is_still_said_to_have_changed', (
      tester,
    ) async {
      t = tester;
      await prep(anna);
      await open(tester);
      f.setupFile.deleteSync();

      await tester.tap(_confirm);
      await settle(tester);

      expect(find.textContaining('changed while'), findsOneWidget);
      expect(confirmed, isEmpty);
    });
  });

  group('the household answer is guarded the moment it arrives', () {
    Future<Completer<void>> confirmWithHouseholdHeld(
      WidgetTester tester,
    ) async {
      await prep(anna);
      await open(tester);
      final gate = householdGate = Completer<void>();
      final asked = householdAsks;
      await tester.tap(_confirm);
      // The record is read again before the household is asked: wait until it is out.
      await settleOrFail(
        tester,
        done: () => householdAsks > asked,
        what: 'the household to be asked at confirm',
      );
      await settle(tester);
      expect(confirmed, isEmpty);
      return gate;
    }

    testWidgets('leaving_while_the_household_is_out', (tester) async {
      t = tester;
      final gate = await confirmWithHouseholdHeld(tester);

      await tester.tap(_leave);
      await tester.pump();
      gate.complete();
      await settle(tester);

      expect(confirmed, isEmpty);
      expect(left, 1);
    });

    testWidgets('disposal_while_the_household_is_out', (tester) async {
      t = tester;
      final gate = await confirmWithHouseholdHeld(tester);

      await tester.pumpWidget(const SizedBox());
      gate.complete();
      await settle(tester);

      expect(confirmed, isEmpty);
    });

    testWidgets('a_swapped_session_while_the_household_is_out', (tester) async {
      t = tester;
      final gate = await confirmWithHouseholdHeld(tester);

      session = Object();
      householdGate = null;
      await tester.pumpWidget(screen());
      gate.complete();
      await settle(tester);

      expect(confirmed, isEmpty);
    });

    testWidgets('the_session_not_current_while_the_household_is_out', (
      tester,
    ) async {
      t = tester;
      final gate = await confirmWithHouseholdHeld(tester);

      current = false;
      gate.complete();
      await settle(tester);

      expect(confirmed, isEmpty);
      expect(find.textContaining('account changed'), findsOneWidget);
    });
  });
}
