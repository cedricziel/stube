// The foreground progress row (task 4.3h): one row for ONE batch over the real
// foreground import, showing the engine's current state first and every later
// change, never another batch's, a generation's that is over or a success the
// engine did not report; Cancel reaches the engine once and a cleanup that did
// not work stays visible with its retry. Real engine, real queue (a file
// database), real staging, a fake server whose answers are held; widgets are
// disposed with a response and a cancel in flight.

import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_progress_row.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/share_intake.dart' show NativeShare;
import 'package:stube_ui/stube_ui.dart';

import 'foreground_support.dart';
import 'planner_support.dart' show blake3Of;
import 'support.dart';

SendConditions household(String id) => SendConditions(
  network: const NetworkState(link: NetworkLink.wifi),
  session: ada,
  household: id,
);

final cancel = find.byKey(const ValueKey('import-cancel'));
final resume = find.byKey(const ValueKey('import-resume'));
final retry = find.byKey(const ValueKey('import-retry'));

/// Everything the person can read on screen, from the text and the semantics.
String _everything(WidgetTester tester) {
  final words = <String>[
    for (final t in tester.widgetList<Text>(find.byType(Text)))
      t.data ?? t.textSpan?.toPlainText() ?? '',
  ];
  void walk(SemanticsNode node) {
    final data = node.getSemanticsData();
    words
      ..add(data.label)
      ..add(data.value)
      ..add(data.hint);
    node.visitChildren((c) {
      walk(c);
      return true;
    });
  }

  final root =
      tester.binding.rootPipelineOwner.semanticsOwner?.rootSemanticsNode;
  if (root != null) walk(root);
  return words.join('\n');
}

final class Pane {
  Pane(this.tester, this.h, this.dir);

  final WidgetTester tester;
  Harness h;
  final Directory dir;
  final List<Future<void> Function()> releases = [];

  Future<T> io<T>(Future<T> Function() body) async =>
      (await tester.runAsync(body)) as T;

  Future<void> frames([int n = 8]) async {
    for (var i = 0; i < n; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump(const Duration(milliseconds: 50));
    }
  }

  Future<void> waitFor(bool Function() done) async {
    for (var i = 0; i < 400 && !done(); i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 5)),
      );
      await tester.pump();
    }
    expect(done(), isTrue, reason: 'the condition never held');
  }

  Future<void> tap(Finder finder) async {
    await io(() async => tester.tap(finder));
    await frames(3);
  }

  /// Taps [finder] [times] at once, with no frame in between.
  Future<void> tapAll(Finder finder, int times) => io(() async {
    for (var i = 0; i < times; i++) {
      await tester.tap(finder, warnIfMissed: false);
    }
  });

  Future<Submission> share({int size = 40, int id = 1}) => io(() async {
    h.bridge.declared[0] = size;
    h.bridge.active = NativeShare(shareId: id, itemCount: h.bridge.items);
    return h.engine.submit(await h.stage());
  });

  /// Holds the next chunk upload; the returned function lets it go. The gate
  /// is made in the real zone: a completer made in the test's fake zone
  /// delivers to its listeners only when that zone is pumped, and nothing
  /// pumps it while a test waits for the real server (the hang this fixes).
  Future<Future<void> Function()> holdUpload() => io(() async {
    final go = h.server.hold((s) => s.method == 'PATCH');
    var released = false;
    Future<void> release() => io(() async {
      if (released) return;
      released = true;
      try {
        go();
      } on StateError {
        // already released
      }
    });

    releases.add(release);
    return release;
  });

  /// A gate made in the real zone, for a test that holds an engine step.
  Future<Completer<void>> gate() => io(() async => Completer<void>());

  Future<void> uploadHeld() => io(() => h.server.held!.future);

  Widget app(List<Widget> rows, {double scale = 1}) => MaterialApp(
    theme: StubeTheme.light(),
    builder: (context, child) => MediaQuery(
      data: MediaQuery.of(context)
          .copyWith(textScaler: TextScaler.linear(scale)),
      child: child!,
    ),
    home: Scaffold(body: ListView(children: rows)),
  );

  ImportProgressRow row(String batch) => ImportProgressRow(
    key: ValueKey('row-$batch'),
    source: ImportRowSource.of(h.engine),
    batchId: batch,
  );

  Future<void> show(List<String> batches, {double scale = 1}) async {
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      app([for (final b in batches) row(b)], scale: scale),
    );
    await frames(2);
  }

  Future<void> idle() => io(() => h.engine.whenIdle());

  // The upload worker can go idle while cancelBatch is still deleting staging.
  Future<void> waitForDeletion(String batchId) {
    final batch = Directory('${h.rig.area.accountDirectory.path}/$batchId');
    return waitFor(() => !batch.existsSync());
  }

  void noIdentifiers() {
    final text = _everything(tester);
    for (final planted in [
      RegExp(r'\bb\d+\b'),
      RegExp('stube:photos'),
      RegExp('IMG_'),
      RegExp('home.example'),
      RegExp('tok'),
      RegExp('/'),
      RegExp('Exception'),
      RegExp('FileSystem'),
      RegExp('household_mismatch'),
      RegExp('auth_retry'),
    ]) {
      expect(text, isNot(contains(planted)), reason: 'on screen: $text');
    }
  }
}

Future<void> scenario(
  WidgetTester tester,
  Future<void> Function(Pane p) body, {
  int items = 1,
}) async {
  final dir = Directory.systemTemp.createTempSync('stube-progress-row-');
  final h = await tester.runAsync(
    () => Harness.open(executor: NativeDatabase(File('${dir.path}/queue.db'))),
  );
  final semantics = tester.ensureSemantics();
  final p = Pane(tester, h!, dir);
  h.bridge.items = items;
  for (var i = 0; i < items; i++) {
    h.bridge.declared[i] = 40;
  }
  try {
    await body(p);
  } finally {
    for (final release in p.releases) {
      await release();
    }
    await tester.pumpWidget(const SizedBox());
    semantics.dispose();
    await tester.runAsync(() async {
      await p.h.engine.whenIdle();
      await p.h.dispose();
    });
    dir.deleteSync(recursive: true);
  }
}

void main() {
  group('no event is missed', () {
    testWidgets('a row mounted late shows where the batch is now, then every '
        'later change', (tester) async {
      await scenario(tester, (p) async {
        final release = await p.holdUpload();
        await p.share();
        await p.uploadHeld();

        await p.show(['b1']);

        expect(find.textContaining('Uploading'), findsOneWidget);
        expect(find.textContaining('0 of 1'), findsOneWidget);
        expect(cancel, findsOneWidget);

        await release();
        await p.idle();
        await p.frames();

        expect(find.textContaining('Done'), findsOneWidget);
        expect(find.textContaining('1 of 1'), findsOneWidget);
        expect(cancel, findsNothing);
      });
    });
  });

  group('the counts are what was added', () {
    testWidgets('a share the library already holds says nothing was added', (
      tester,
    ) async {
      await scenario(tester, (p) async {
        p.h.rig.plannerServer.library[blake3Of(shared(40))] = 'asset-1';
        await p.show(['b1']);
        await p.share();
        await p.idle();
        await p.frames();

        expect(find.textContaining('Done'), findsOneWidget);
        expect(find.textContaining('0 of 1 added'), findsOneWidget);
        expect(find.textContaining('1 left out'), findsOneWidget);
        expect(find.textContaining('1 of 1'), findsNothing);
        p.noIdentifiers();
      });
    });
  });

  group('Cancel reaches the engine once', () {
    testWidgets('taps at once and one while the abort is held abort the '
        'upload once and delete the staging', (tester) async {
      await scenario(tester, (p) async {
        final release = await p.holdUpload();
        final abortGate = await p.gate();
        p.h.rig.aborts.after = (_) => abortGate.future;
        await p.share();
        await p.uploadHeld();
        await p.show(['b1']);

        await p.tapAll(cancel, 2);
        await p.waitFor(
          () =>
              p.h.rig.aborts.paths.isNotEmpty &&
              find.textContaining('Cancelling').evaluate().isNotEmpty,
        );
        expect(find.textContaining('Cancelling'), findsOneWidget);
        expect(p.h.rig.aborts.paths, hasLength(1));
        await p.tapAll(cancel, 1);

        abortGate.complete();
        await release();
        await p.idle();
        await p.waitForDeletion('b1');
        await p.waitFor(
          () => find.textContaining('Cancelled').evaluate().isNotEmpty,
        );

        expect(find.textContaining('Cancelled'), findsOneWidget);
        expect(find.textContaining('Done'), findsNothing);
        expect(cancel, findsNothing);
        expect(p.h.rig.aborts.paths, hasLength(1), reason: 'one abort DELETE');
        expect(await p.io(p.h.rig.area.stagedBytes), 0);
        expect(retry, findsNothing);
        p.noIdentifiers();
      });
    });

    testWidgets('a parent that rebuilds the row with a new wrapper of the same '
        'engine during a held cancel does not reset it', (tester) async {
      await scenario(tester, (p) async {
        final release = await p.holdUpload();
        final abortGate = await p.gate();
        p.h.rig.aborts.after = (_) => abortGate.future;
        await p.share();
        await p.uploadHeld();
        await p.show(['b1']);
        await p.tap(cancel);
        expect(find.textContaining('Cancelling'), findsOneWidget);

        await tester.pumpWidget(p.app([p.row('b1')]));
        await p.frames(2);

        expect(find.textContaining('Cancelling'), findsOneWidget);
        expect(tester.widget<TextButton>(cancel).onPressed, isNull);
        await p.tapAll(cancel, 1);
        expect(p.h.rig.aborts.paths, hasLength(1));

        abortGate.complete();
        await release();
        await p.idle();
        await p.frames();
        expect(find.textContaining('Cancelled'), findsOneWidget);
        expect(p.h.rig.aborts.paths, hasLength(1));
      });
    });

    testWidgets('a cleanup that failed is said so, its retry is one attempt '
        'per tap and clears once the copies are gone', (tester) async {
      await scenario(tester, (p) async {
        final release = await p.holdUpload();
        final owed = find.textContaining("Couldn't remove temporary copies");
        bool retryReady() => tester
            .widgetList<TextButton>(retry)
            .any((b) => b.onPressed != null);
        var deletes = 0;
        p.h.rig.beforeStagingDelete = (_) async => deletes++;
        p.h.rig.stagingDeleteFails = true;
        await p.share();
        await p.uploadHeld();
        await p.show(['b1']);

        await p.tap(cancel);
        await release();
        await p.idle();
        // The cancel's cleanup runs on after the engine is idle: wait for what
        // it ends in, not for a fixed number of frames.
        await p.waitFor(() => owed.evaluate().isNotEmpty && retryReady());

        expect(find.textContaining('Cancelled'), findsOneWidget);
        expect(owed, findsOneWidget);
        expect(retry, findsOneWidget);
        expect(await p.io(p.h.rig.area.stagedBytes), greaterThan(0));
        final before = deletes;

        await p.tap(retry);
        await p.waitFor(() => deletes == before + 1 && retryReady());
        expect(deletes, before + 1);
        expect(owed, findsOneWidget);
        expect(retry, findsOneWidget, reason: 'still failing: still offered');

        p.h.rig.stagingDeleteFails = false;
        await p.tapAll(retry, 2);
        await p.waitFor(() => owed.evaluate().isEmpty);

        expect(deletes, before + 2, reason: 'a double tap is one attempt');
        expect(owed, findsNothing);
        expect(retry, findsNothing);
        expect(find.textContaining('Cancelled'), findsOneWidget);
        expect(await p.io(p.h.rig.area.stagedBytes), 0);
        p.noIdentifiers();
      });
    });

    testWidgets('a finished share whose copies could not be removed is done '
        'and says so, with the retry', (tester) async {
      await scenario(tester, (p) async {
        p.h.rig.stagingDeleteFails = true;
        await p.show(['b1']);
        await p.share();
        await p.idle();
        // The copies are removed (or not) in real IO after the engine is idle: wait for the row.
        await p.waitFor(
          () =>
              find
                  .textContaining("Couldn't remove temporary copies")
                  .evaluate()
                  .isNotEmpty &&
              retry.evaluate().isNotEmpty,
        );

        expect(find.textContaining('Done'), findsOneWidget);
        expect(
          find.textContaining("Couldn't remove temporary copies"),
          findsOneWidget,
        );
        expect(retry, findsOneWidget);

        p.h.rig.stagingDeleteFails = false;
        await p.tap(retry);
        await p.waitFor(() => retry.evaluate().isEmpty);

        expect(retry, findsNothing);
        expect(find.textContaining('Done'), findsOneWidget);
        expect(await p.io(p.h.rig.area.stagedBytes), 0);
      });
    });
  });

  group('cleanup is the row\'s own batch', () {
    Finder inRow(String batch, Finder f) =>
        find.descendant(of: find.byKey(ValueKey('row-$batch')), matching: f);

    testWidgets('clearing one row\'s copies leaves the other row pending, and '
        'a removal that failed is never shown clean', (tester) async {
      await scenario(tester, (p) async {
        final release = await p.holdUpload();
        p.h.rig.stagingDeleteFails = true;
        await p.share();
        await p.uploadHeld();
        await p.share(size: 50, id: 2);
        await p.show(['b1', 'b2']);
        await p.tap(inRow('b1', cancel));
        await release();
        await p.idle();
        await p.frames();
        final pending = find.textContaining("Couldn't remove temporary copies");
        expect(pending, findsNWidgets(2));

        p.h.rig.stagingDeleteFails = false;
        await p.tap(inRow('b1', retry));
        // The removal is real IO: wait for it instead of a fixed number of frames.
        await p.waitFor(() => !p.h.engine.cleanupOwed('b1'));
        await p.frames();

        expect(p.h.engine.cleanupOwed('b1'), isFalse);
        expect(p.h.engine.cleanupOwed('b2'), isTrue);
        expect(inRow('b1', pending), findsNothing);
        expect(inRow('b2', pending), findsOneWidget);

        p.h.rig.stagingDeleteFails = true;
        await p.tap(inRow('b2', retry));
        await p.frames();
        expect(inRow('b2', pending), findsOneWidget, reason: 'still owed');

        p.h.rig.stagingDeleteFails = false;
        await p.tap(inRow('b2', retry));
        await p.waitFor(() => !p.h.engine.cleanupOwed('b2'));
        await p.frames();
        expect(pending, findsNothing);
        expect(await p.io(p.h.rig.area.stagedBytes), 0);
      });
    });
  });

  group('the status is the engine\'s own', () {
    testWidgets('a paused share says why in fixed words, offers Resume and '
        'is not called done; Resume runs it again', (tester) async {
      await scenario(tester, (p) async {
        final gate = p.h.rig.plannerServer.checkGate = await p.gate();
        await p.show(['b1']);
        await p.share();
        await p.waitFor(() => p.h.rig.plannerServer.checks.isNotEmpty);
        p.h.rig.now = household('h2');
        gate.complete();
        await p.idle();
        await p.frames();

        expect(find.textContaining('Paused'), findsOneWidget);
        expect(
          find.textContaining('Waiting for the account this was shared for'),
          findsOneWidget,
        );
        expect(find.textContaining('Done'), findsNothing);
        expect(find.textContaining('library'), findsNothing);
        expect(resume, findsOneWidget);
        expect(cancel, findsOneWidget);
        p.noIdentifiers();

        p.h.rig.now = household('h1');
        await p.tap(resume);
        await p.idle();
        await p.frames();

        expect(find.textContaining('Done'), findsOneWidget);
        expect(resume, findsNothing);
      });
    });
  });

  group('a row that is gone takes nothing late', () {
    testWidgets('disposed with a response held, the engine ends the run and '
        'nothing throws', (tester) async {
      await scenario(tester, (p) async {
        final release = await p.holdUpload();
        await p.share();
        await p.uploadHeld();
        await p.show(['b1']);

        await tester.pumpWidget(const SizedBox());
        await release();
        await p.idle();
        await p.frames(3);

        expect(tester.takeException(), isNull);
        expect(p.h.engine.current('b1')!.phase, ImportPhase.done);
      });
    });

    testWidgets('disposed with a cancel in flight, the cancel is the one and '
        'the engine ends the run', (tester) async {
      await scenario(tester, (p) async {
        final release = await p.holdUpload();
        final abortGate = await p.gate();
        p.h.rig.aborts.after = (_) => abortGate.future;
        await p.share();
        await p.uploadHeld();
        await p.show(['b1']);
        await p.tap(cancel);
        expect(find.textContaining('Cancelling'), findsOneWidget);

        await tester.pumpWidget(const SizedBox());
        abortGate.complete();
        await release();
        await p.idle();
        await p.waitForDeletion('b1');
        await tester.pump();

        expect(tester.takeException(), isNull);
        expect(p.h.rig.aborts.paths, hasLength(1));
        expect(p.h.engine.current('b1')!.phase, ImportPhase.cancelled);
        expect(await p.io(p.h.rig.area.stagedBytes), 0);
      });
    });
  });
}
