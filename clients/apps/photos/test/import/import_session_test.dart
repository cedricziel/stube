// The writable import of one session (photos-share-import 4.3): made only on the first call of
// `open`, bound to the session's binding, answering the gate's reading, and ended for good.

import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:photos/import/import_session.dart';
import 'package:photos/import/import_sign_out_intent.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:sqlite3/sqlite3.dart' show OpenMode, sqlite3;
import 'package:stube_core/stube_core.dart' show AccountSession;

import 'composition_support.dart' show CompositionWire, compSession;
import 'share_intake_support.dart' show FakeBridge;

void main() {
  late AccountSession session;
  late Directory scratch;
  late Directory durable;
  late AccountSelection ledger;
  late AccountScope scope;
  late FakeBridge bridge;
  ImportSessionStamp? stamp;
  bool? moduleOn;
  late List<ImportQueue> queues;
  late ImportSession import;
  var writerOpens = 0;
  var conditionReads = 0;
  // Held (and observed) from the test: what the read of the phone and the open of the writer do.
  Future<void> Function()? onConditions;
  Future<void> Function()? onWriter;
  Object? writerFails;
  late Completer<void> holdWriter;

  ImportSession make({
    bool Function(AccountSession)? photosModuleOn,
    Duration stopWait = const Duration(milliseconds: 100),
  }) => ImportSession(
    session: session,
    durable: durable,
    scope: scope,
    stamp: () => stamp,
    bridge: bridge,
    httpClient: CompositionWire(),
    conditions: () async {
      conditionReads++;
      await onConditions?.call();
      return const DeviceConditions(
        network: NetworkState(link: NetworkLink.wifi),
      );
    },
    freeSpace: (_) async => 1 << 40,
    onAuthenticationFailure: (_) async {},
    ledger: ledger,
    photosModuleOn: photosModuleOn,
    openWriter: (executor, scope, {conditions}) async {
      writerOpens++;
      await onWriter?.call();
      final failure = writerFails;
      if (failure != null) {
        writerFails = null;
        throw failure;
      }
      final q = await ImportQueue.open(executor, scope, conditions: conditions);
      queues.add(q);
      return q;
    },
    stopWait: stopWait,
    conditionsEvery: const Duration(milliseconds: 20),
    watchEvery: const Duration(milliseconds: 10),
  );

  setUp(() async {
    final made = await compSession((_) async => throw StateError('no refresh'));
    session = made.$1;
    scratch = made.$2;
    durable = Directory('${scratch.path}/durable');
    ledger = AccountSelection(File('${scratch.path}/selection.json'));
    scope = backupScopeFor(session.record.server, session.record.accountId);
    bridge = FakeBridge();
    stamp = ImportSessionStamp(
      scope: scope,
      household: 'h1',
      tokenGeneration: 3,
      aclEpoch: 0,
    );
    moduleOn = null;
    queues = [];
    writerOpens = 0;
    conditionReads = 0;
    onConditions = null;
    onWriter = null;
    writerFails = null;
    import = make(photosModuleOn: (_) => moduleOn ?? false);
  });

  tearDown(() async {
    await import.end();
    await bridge.dispose();
    await scratch.delete(recursive: true);
  });

  test('nothing exists until open is called', () async {
    expect(durable.existsSync(), isFalse);
    expect(import.composition, isNull);
    expect(import.queue, isNull);
    await import.read();
    expect(durable.existsSync(), isFalse);
    expect(queues, isEmpty);
  });

  test(
    'open makes the account queue and staging under its own folder, once',
    () async {
      final first = await import.open();
      final second = await import.open();

      expect(first, isNotNull);
      expect(identical(first, second), isTrue);
      expect(importQueueFileFor(durable).existsSync(), isTrue);
      expect(queues, hasLength(1));
      expect(queues.single.scope, scope);
      expect(import.openedUnder, stamp);
      expect(import.conditionsNow?.network.link, NetworkLink.wifi);
      expect(import.conditionsNow?.session, scope);
      expect(import.conditionsNow?.household, 'h1');
    },
  );

  test(
    'the phone is read again on demand, and not once the import ended',
    () async {
      await import.open();
      final before = conditionReads;

      await import.refreshConditions();
      expect(conditionReads, before + 1);

      await import.end();
      await import.refreshConditions();
      expect(
        conditionReads,
        before + 1,
        reason: 'nothing is read for an ended import',
      );
    },
  );

  test('an existing file with no scope row is not pinned or resumed while a sign-out is owed', () async {
    final file = importQueueFileFor(durable)
      ..parent.createSync(recursive: true);
    final seeded = await ImportQueue.open(NativeDatabase(file), scope);
    final at = DateTime.utc(2026, 1, 1);
    await seeded.createBatch(
      id: 'b1',
      owner: scope,
      householdId: 'h1',
      createdAt: at,
      confirmedAt: at,
    );
    await seeded.addItem(
      id: 'b1-i',
      batchId: 'b1',
      part: 'single',
      stagedName: 'b1-file',
      displayName: 'b1.jpg',
      mediaType: 'image/jpeg',
      size: 10,
    );
    await seeded.close();
    sqlite3.open(file.path)
      ..execute('DELETE FROM import_scope')
      ..close();
    expect(await recordSignOutIntent(durable), isNotNull);
    final bytes = file.readAsBytesSync();

    expect(await import.open(), isNull);

    expect(writerOpens, 0, reason: 'no writer was opened over it');
    expect(file.readAsBytesSync(), bytes);
    final check = sqlite3.open(file.path, mode: OpenMode.readOnly);
    expect(
      check.select('SELECT count(*) AS n FROM import_scope').single['n'],
      0,
      reason: 'no scope row was inserted',
    );
    check.close();
    expect(importSignOutPending(durable), isTrue);
  });

  test('concurrent opens make one import', () async {
    final both = await Future.wait([import.open(), import.open()]);
    expect(identical(both[0], both[1]), isTrue);
    expect(queues, hasLength(1));
  });

  test('no binding, or another account\'s, opens nothing', () async {
    stamp = null;
    expect(await import.open(), isNull);
    stamp = ImportSessionStamp(
      scope: const AccountScope(server: 'https://other.example', account: 'x'),
      household: 'h1',
      tokenGeneration: 1,
      aclEpoch: 0,
    );
    expect(await import.open(), isNull);
    expect(durable.existsSync(), isFalse);
    expect(queues, isEmpty);
  });

  group('the reading the gate asks', () {
    test(
      'is the binding\'s account and household, at its generation',
      () async {
        final view = await import.read() as EligibilityView;
        expect(view.accounts, [EligibleAccount(scope: scope, household: 'h1')]);
        expect(view.generation, 3);
        expect(view.unbound, isEmpty);
        expect(view.signedOut, isEmpty);
      },
    );

    test(
      'has the Photos module off unless the injected answer says on',
      () async {
        expect(
          (await import.read() as EligibilityView).photosModuleOn,
          isFalse,
        );
        moduleOn = true;
        expect((await import.read() as EligibilityView).photosModuleOn, isTrue);

        final unanswered = make();
        expect(
          (await unanswered.read() as EligibilityView).photosModuleOn,
          isFalse,
        );
      },
    );

    test('says unbound without a binding and signed out once ended', () async {
      stamp = null;
      final unbound = await import.read() as EligibilityView;
      expect(unbound.accounts, isEmpty);
      expect(unbound.unbound, {scope});

      stamp = ImportSessionStamp(
        scope: scope,
        household: 'h1',
        tokenGeneration: 3,
        aclEpoch: 0,
      );
      await import.end();
      final ended = await import.read() as EligibilityView;
      expect(ended.accounts, isEmpty);
      expect(ended.signedOut, {scope});
    });
  });

  group('end', () {
    test(
      'is final: ended completes, the queue closes, nothing opens again',
      () async {
        await import.open();
        var completed = false;
        unawaited(import.ended.then((_) => completed = true));

        await import.end();
        await Future<void>.delayed(Duration.zero);

        expect(import.isEnded, isTrue);
        expect(completed, isTrue);
        expect(import.composition, isNull);
        expect(import.stampNow, isNull);
        expect(await import.open(), isNull);
        expect(queues, hasLength(1));
        await expectLater(queues.single.batches(), throwsA(anything));
        expect(import.conditionsNow?.network.link, NetworkLink.none);
      },
    );

    test('stops reading the phone, and starts again for nothing', () async {
      await import.open();
      await Future<void>.delayed(const Duration(milliseconds: 100));
      expect(conditionReads, greaterThan(1));

      await import.end();
      final atEnd = conditionReads;
      await Future<void>.delayed(const Duration(milliseconds: 100));

      expect(conditionReads, atEnd);
    });

    test('before open makes nothing', () async {
      await import.end();
      await import.end();
      expect(await import.open(), isNull);
      expect(durable.existsSync(), isFalse);
      expect(queues, isEmpty);
    });
  });

  group('open lifecycle', () {
    ImportSessionStamp moved() => ImportSessionStamp(
      scope: scope,
      household: 'h2',
      tokenGeneration: 4,
      aclEpoch: 0,
    );

    test('an end during the conditions read opens no writer; it returns only after the read is released', () async {
      import = make(
        photosModuleOn: (_) => false,
        stopWait: const Duration(seconds: 30),
      );
      final entered = Completer<void>();
      final hold = Completer<void>();
      onConditions = () {
        if (!entered.isCompleted) entered.complete();
        return hold.future;
      };
      final opening = import.open();
      await entered.future;

      var returned = false;
      final ending = import.end().whenComplete(() => returned = true);
      expect(
        import.isEnded,
        isTrue,
        reason: 'ended at once, not when it returns',
      );
      await pumpEventQueue();
      expect(returned, isFalse, reason: 'the pending open is still running');
      hold.complete();
      await ending;

      expect(await opening, isNull);
      expect(writerOpens, 0);
      expect(queues, isEmpty);
      expect(await import.open(), isNull);
    });

    test(
      'a binding that moves during the conditions read opens no writer',
      () async {
        final entered = Completer<void>();
        final hold = Completer<void>();
        onConditions = () {
          if (!entered.isCompleted) entered.complete();
          return hold.future;
        };
        final opening = import.open();
        await entered.future;

        stamp = moved();
        hold.complete();

        expect(await opening, isNull);
        expect(writerOpens, 0);
        expect(import.queue, isNull);
      },
    );

    test('a binding that moves while the writer opens closes the late queue and publishes nothing', () async {
      final entered = Completer<void>();
      final hold = Completer<void>();
      onWriter = () {
        if (!entered.isCompleted) entered.complete();
        return hold.future;
      };
      final opening = import.open();
      await entered.future;
      final readsBefore = conditionReads;

      stamp = moved();
      hold.complete();

      expect(await opening, isNull);
      expect(writerOpens, 1);
      await expectLater(queues.single.batches(), throwsA(anything));
      expect(import.composition, isNull);
      expect(import.queue, isNull);
      expect(import.conditionsNow, isNull);
      // No periodic read was started for what was never published.
      await Future<void>.delayed(const Duration(milliseconds: 100));
      expect(conditionReads, readsBefore);
    });

    // The writer is held inside its open: [entered] says it is there, [hold] lets it go.
    Future<Future<Object?>> holdingWriter({Object? fails}) async {
      final entered = Completer<void>();
      onWriter = () {
        if (!entered.isCompleted) entered.complete();
        return holdWriter.future;
      };
      writerFails = fails;
      final opening = import.open();
      await entered.future;
      return opening;
    }

    group('an end while the writer opens', () {
      setUp(() {
        holdWriter = Completer<void>();
        import = make(
          photosModuleOn: (_) => false,
          stopWait: const Duration(seconds: 30),
        );
      });

      test('is ended at once, returns only after the late queue is closed, publishes nothing', () async {
        final opening = await holdingWriter();

        var returned = false;
        final ending = import.end().whenComplete(() => returned = true);
        expect(import.isEnded, isTrue);
        await pumpEventQueue();
        expect(returned, isFalse, reason: 'the writer is still opening');
        expect(queues, isEmpty);

        holdWriter.complete();
        await ending;

        // The queue the held open produced is closed by the time end returns.
        expect(queues, hasLength(1));
        await expectLater(queues.single.batches(), throwsA(anything));
        expect(await opening, isNull);
        expect(import.composition, isNull);
        expect(import.queue, isNull);
        expect(import.conditionsNow, isNull);
      });

      test('concurrent ends share one teardown and none returns before the queue is closed', () async {
        final opening = await holdingWriter();

        final a = import.end();
        final b = import.end();
        final c = import.end();
        expect(identical(a, b) && identical(b, c), isTrue);
        var returned = 0;
        for (final f in [a, b, c]) {
          unawaited(f.whenComplete(() => returned++));
        }
        await pumpEventQueue();
        expect(returned, 0);

        holdWriter.complete();
        await Future.wait([a, b, c]);

        expect(returned, 3);
        await expectLater(queues.single.batches(), throwsA(anything));
        expect(await opening, isNull);
        // A later call is the same, finished teardown.
        await import.end();
      });

      test('a writer that fails after entering still lets end return, with nothing published', () async {
        final opening = await holdingWriter(fails: StateError('writer'));
        final failed = expectLater(opening, throwsStateError);

        final ending = import.end();
        holdWriter.complete();
        await ending;
        await failed;

        expect(queues, isEmpty);
        expect(import.composition, isNull);
        expect(import.queue, isNull);
      });
    });

    test('a writer held past the bound: end returns at the bound, the late queue is still closed', () async {
      import = make(photosModuleOn: (_) => false);
      holdWriter = Completer<void>();
      final opening = await holdingWriter();
      final readsBefore = conditionReads;

      await import
          .end(); // returns at stopWait (100 ms) with the writer still held
      expect(queues, isEmpty, reason: 'the writer has not come back yet');
      expect(import.isEnded, isTrue);

      holdWriter.complete();

      expect(await opening, isNull);
      expect(queues, hasLength(1));
      await expectLater(queues.single.batches(), throwsA(anything));
      expect(import.composition, isNull);
      expect(import.conditionsNow, isNull);
      await pumpEventQueue();
      expect(
        conditionReads,
        readsBefore,
        reason: 'no timer was started for it',
      );
    });

    test('a transient failure rejects the open, and a retry succeeds; concurrent opens share one attempt', () async {
      final entered = Completer<void>();
      final hold = Completer<void>();
      onWriter = () {
        if (!entered.isCompleted) entered.complete();
        return hold.future;
      };
      writerFails = StateError('transient');
      final first = import.open();
      final second = import.open();
      final firstFailed = expectLater(first, throwsStateError);
      final secondFailed = expectLater(second, throwsStateError);
      await entered.future;
      expect(writerOpens, 1);
      hold.complete();
      await firstFailed;
      await secondFailed;
      expect(writerOpens, 1);
      expect(import.composition, isNull);

      onWriter = null;
      final retried = await import.open();

      expect(retried, isNotNull);
      expect(writerOpens, 2);
      expect(queues, hasLength(1));
    });

    test('a failed attempt of a moved binding is cleared: the next open under a live binding succeeds', () async {
      final entered = Completer<void>();
      final hold = Completer<void>();
      onWriter = () {
        if (!entered.isCompleted) entered.complete();
        return hold.future;
      };
      final original = stamp;
      final opening = import.open();
      await entered.future;
      stamp = moved();
      hold.complete();
      expect(await opening, isNull);

      stamp = original;
      onWriter = null;
      expect(await import.open(), isNotNull);
      expect(writerOpens, 2);
    });

    test('a made import is reused for the same live binding and never for a moved one', () async {
      final made = await import.open();
      expect(await import.open(), same(made));
      expect(writerOpens, 1);

      stamp = moved();

      expect(await import.open(), isNull);
      expect(writerOpens, 1);
    });
  });
}
