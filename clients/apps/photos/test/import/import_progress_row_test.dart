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

  /// Holds the next chunk upload; [release] lets it go.
  Future<void> Function() holdUpload() {
    final go = h.server.hold((s) => s.method == 'PATCH');
    var released = false;
    Future<void> release() async {
      if (released) return;
      released = true;
      try {
        go();
      } on StateError {
        // already released
      }
    }

    releases.add(release);
    return release;
  }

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
    engine: h.engine,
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
  addTearDown(semantics.dispose);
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
        final release = p.holdUpload();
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

    testWidgets('a row rebuilt as a new widget after the batch is over shows '
        'it at once', (tester) async {
      await scenario(tester, (p) async {
        await p.share();
        await p.idle();
        await p.show(['b1']);
        expect(find.textContaining('Done'), findsOneWidget);

        await tester.pumpWidget(p.app([]));
        await tester.pumpWidget(p.app([p.row('b1')]));
        await p.frames(2);

        expect(find.textContaining('Done'), findsOneWidget);
        expect(find.textContaining('1 of 1'), findsOneWidget);
      });
    });

    testWidgets('a share of three files is counted as the engine settles '
        'them and ends at all three', (tester) async {
      await scenario(tester, items: 3, (p) async {
        await p.show(['b1']);
        await p.share();
        await p.idle();
        await p.frames();

        expect(find.textContaining('3 of 3'), findsOneWidget);
        expect(find.textContaining('Done'), findsOneWidget);
        expect(
          p.h.engine.current('b1')!.settled,
          3,
          reason: 'the row says what the engine says',
        );
      });
    });
  });

  group('the row is its batch\'s alone', () {
    testWidgets('another share running and queued paints nothing on this '
        'row, and each row ends with its own counts', (tester) async {
      await scenario(tester, (p) async {
        await p.show(['b1', 'b2', 'nothing']);
        final release = p.holdUpload();
        await p.share();
        await p.uploadHeld();
        await p.share(id: 2, size: 50);
        await p.frames();

        final first = find.byKey(const ValueKey('row-b1'));
        final second = find.byKey(const ValueKey('row-b2'));
        final none = find.byKey(const ValueKey('row-nothing'));
        expect(
          find.descendant(
            of: first,
            matching: find.textContaining('Uploading'),
          ),
          findsOneWidget,
        );
        expect(
          find.descendant(of: second, matching: find.textContaining('Waiting')),
          findsOneWidget,
        );
        expect(
          find.descendant(
            of: second,
            matching: find.textContaining('Uploading'),
          ),
          findsNothing,
        );
        expect(
          find.descendant(of: none, matching: find.textContaining('Waiting')),
          findsOneWidget,
        );

        await release();
        await p.idle();
        await p.frames();

        expect(
          find.descendant(of: first, matching: find.textContaining('Done')),
          findsOneWidget,
        );
        expect(
          find.descendant(of: second, matching: find.textContaining('Done')),
          findsOneWidget,
        );
        expect(
          find.descendant(of: none, matching: find.textContaining('Done')),
          findsNothing,
        );
      });
    });

    testWidgets('a sign-out stops the row, and nothing that comes late brings '
        'it back, even after the account signed in again', (tester) async {
      await scenario(tester, (p) async {
        final release = p.holdUpload();
        await p.share();
        await p.uploadHeld();
        await p.show(['b1']);

        await p.io(p.h.engine.signOut);
        await p.frames();
        expect(find.textContaining('Stopped'), findsOneWidget);
        expect(find.textContaining('Cancelled'), findsNothing);
        expect(cancel, findsNothing);

        await release();
        await p.idle();
        await p.io(() async => p.h.rig.queue.recoverAfterSignIn());
        await p.frames();

        expect(find.textContaining('Stopped'), findsOneWidget);
        expect(find.textContaining('Done'), findsNothing);
        expect(find.textContaining('Uploading'), findsNothing);
        expect(cancel, findsNothing);
        p.noIdentifiers();
      });
    });
  });

  group('Cancel reaches the engine once', () {
    testWidgets('three taps, one while the abort is held and one after the '
        'end, abort the upload once and delete the staging', (tester) async {
      await scenario(tester, (p) async {
        final release = p.holdUpload();
        final abortGate = Completer<void>();
        p.h.rig.aborts.after = (_) => abortGate.future;
        await p.share();
        await p.uploadHeld();
        await p.show(['b1']);

        await p.tapAll(cancel, 2);
        await p.frames(3);
        expect(find.textContaining('Cancelling'), findsOneWidget);
        expect(p.h.rig.aborts.paths, hasLength(1));
        await p.tapAll(cancel, 1);

        abortGate.complete();
        await release();
        await p.idle();
        await p.frames();

        expect(find.textContaining('Cancelled'), findsOneWidget);
        expect(find.textContaining('Done'), findsNothing);
        expect(cancel, findsNothing);
        await p.tapAll(cancel, 1);
        expect(p.h.rig.aborts.paths, hasLength(1), reason: 'one abort DELETE');
        expect(
          Directory('${p.h.rig.area.accountDirectory.path}/b1').existsSync(),
          isFalse,
        );
        expect(await p.io(p.h.rig.area.stagedBytes), 0);
        expect(retry, findsNothing);
        p.noIdentifiers();
      });
    });

    testWidgets('a cleanup that failed is said so, its retry is one attempt '
        'per tap and clears once the copies are gone', (tester) async {
      await scenario(tester, (p) async {
        final release = p.holdUpload();
        var deletes = 0;
        p.h.rig.beforeStagingDelete = (_) async => deletes++;
        p.h.rig.stagingDeleteFails = true;
        await p.share();
        await p.uploadHeld();
        await p.show(['b1']);

        await p.tap(cancel);
        await release();
        await p.idle();
        await p.frames();

        expect(find.textContaining('Cancelled'), findsOneWidget);
        expect(
          find.textContaining("Couldn't remove the copies"),
          findsOneWidget,
        );
        expect(retry, findsOneWidget);
        expect(await p.io(p.h.rig.area.stagedBytes), greaterThan(0));
        final before = deletes;

        await p.tap(retry);
        expect(deletes, before + 1);
        expect(
          find.textContaining("Couldn't remove the copies"),
          findsOneWidget,
        );
        expect(retry, findsOneWidget, reason: 'still failing: still offered');

        p.h.rig.stagingDeleteFails = false;
        await p.tapAll(retry, 2);
        await p.frames();

        expect(deletes, before + 2, reason: 'a double tap is one attempt');
        expect(find.textContaining("Couldn't remove the copies"), findsNothing);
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
        await p.frames();

        expect(find.textContaining('Done'), findsOneWidget);
        expect(
          find.textContaining("Couldn't remove the copies"),
          findsOneWidget,
        );
        expect(retry, findsOneWidget);

        p.h.rig.stagingDeleteFails = false;
        await p.tap(retry);

        expect(retry, findsNothing);
        expect(find.textContaining('Done'), findsOneWidget);
        expect(await p.io(p.h.rig.area.stagedBytes), 0);
      });
    });
  });

  group('a second share', () {
    testWidgets('waits as its own row; cancelling it aborts nothing and the '
        'running one finishes', (tester) async {
      await scenario(tester, (p) async {
        await p.show(['b1', 'b2']);
        final release = p.holdUpload();
        await p.share();
        await p.uploadHeld();
        await p.share(id: 2, size: 50);
        await p.frames();

        final second = find.byKey(const ValueKey('row-b2'));
        await p.tap(find.descendant(of: second, matching: cancel));
        await p.frames();

        expect(
          find.descendant(
            of: second,
            matching: find.textContaining('Cancelled'),
          ),
          findsOneWidget,
        );
        expect(p.h.rig.aborts.paths, isEmpty, reason: 'the open upload stays');

        await release();
        await p.idle();
        await p.frames();

        final first = find.byKey(const ValueKey('row-b1'));
        expect(
          find.descendant(of: first, matching: find.textContaining('Done')),
          findsOneWidget,
        );
        expect(
          find.descendant(of: second, matching: find.textContaining('Done')),
          findsNothing,
        );
      });
    });

    testWidgets('cancelling the running one starts the queued one', (
      tester,
    ) async {
      await scenario(tester, (p) async {
        await p.show(['b1', 'b2']);
        final release = p.holdUpload();
        await p.share();
        await p.uploadHeld();
        await p.share(id: 2, size: 50);
        await p.frames();

        final first = find.byKey(const ValueKey('row-b1'));
        await p.tap(find.descendant(of: first, matching: cancel));
        await release();
        await p.idle();
        await p.frames();

        expect(
          find.descendant(
            of: first,
            matching: find.textContaining('Cancelled'),
          ),
          findsOneWidget,
        );
        expect(
          find.descendant(
            of: find.byKey(const ValueKey('row-b2')),
            matching: find.textContaining('Done'),
          ),
          findsOneWidget,
        );
        expect(p.h.rig.aborts.paths, hasLength(1));
      });
    });
  });

  group('the status is the engine\'s own', () {
    testWidgets('a paused share says why in fixed words, offers Resume and '
        'is not called done; Resume runs it again', (tester) async {
      await scenario(tester, (p) async {
        final gate = p.h.rig.plannerServer.checkGate = Completer<void>();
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

    test('every reason the engine gives has fixed words that name none of '
        'it, and the album step is never success', () {
      const reasons = [
        'offline',
        'roaming',
        'waiting_for_wifi',
        'no_conditions',
        'conditions_unavailable',
        'account_mismatch',
        'household_mismatch',
        'access',
        'unavailable',
        'unreadable',
        'internal',
        'interrupted',
        'auth_retry',
        'folder_unknown',
        'folder_shared',
        'folder_unverified',
        'name_conflict',
        'content_changed',
        'blob_missing',
        'motion_first',
        'waiting_asset',
        'not_added_to_album',
        'adding_to_album',
        'waiting',
        'secret /path/IMG_0.jpg',
      ];
      for (final reason in [...reasons, null]) {
        final words = ImportRowWords.pause(reason);
        expect(words, isNotEmpty);
        expect(words, isNot(contains('_')));
        expect(words, isNot(contains('/')));
        expect(words.toLowerCase(), isNot(contains('done')));
        expect(words.toLowerCase(), isNot(contains('added to your library')));
      }
      expect(ImportRowWords.pause('waiting_asset'), contains('album'));
      expect(ImportRowWords.pause('not_added_to_album'), contains('album'));
    });

    testWidgets('nothing on screen names a batch, a path, a file, the server '
        'or an error, in any state, and the text and semantics say it at '
        'twice the size', (tester) async {
      await scenario(tester, (p) async {
        final release = p.holdUpload();
        await p.share();
        await p.uploadHeld();
        await p.show(['b1'], scale: 2);

        expect(tester.takeException(), isNull);
        p.noIdentifiers();
        final status = find.ancestor(
          of: find.textContaining('Uploading'),
          matching: find.byWidgetPredicate(
            (w) => w is Semantics && w.properties.liveRegion == true,
          ),
        );
        expect(status, findsWidgets);
        expect(tester.getSize(cancel).height, greaterThanOrEqualTo(44));

        await release();
        await p.idle();
        await p.frames();
        expect(tester.takeException(), isNull);
        p.noIdentifiers();
      });
    });
  });

  group('a row that is gone takes nothing late', () {
    testWidgets('disposed with a response held, the engine ends the run and '
        'nothing throws', (tester) async {
      await scenario(tester, (p) async {
        final release = p.holdUpload();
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
        final release = p.holdUpload();
        final abortGate = Completer<void>();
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
        await p.frames(3);

        expect(tester.takeException(), isNull);
        expect(p.h.rig.aborts.paths, hasLength(1));
        expect(p.h.engine.current('b1')!.phase, ImportPhase.cancelled);
        expect(await p.io(p.h.rig.area.stagedBytes), 0);
      });
    });

    test('no screen or route constructs the row yet', () {
      final owners = <String>[];
      for (final f in Directory('lib').listSync(recursive: true)) {
        if (f is! File || !f.path.endsWith('.dart')) continue;
        if (f.path.startsWith('lib/import/')) continue;
        if (RegExp(r'\b(ImportProgressRow|ImportRowController)\(')
            .hasMatch(f.readAsStringSync())) {
          owners.add(f.path);
        }
      }
      expect(owners, isEmpty);
    });
  });
}
