// The progress row's words and buttons for every state of the engine's own
// reading (task 4.3h), with a scripted source and no engine: what each phase
// says, that "Done" is said only for the engine's `done`, that a stop says how
// far it got, that owed cleanup is never reported clean, one Cancel per tap
// and the row at text scale 2.0, right to left, in both themes.

import 'dart:async';
import 'dart:io';

import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_progress_row.dart';
import 'package:stube_ui/stube_ui.dart';

final class ScriptedSource implements ImportRowSource {
  ScriptedSource(this.reading);

  ImportProgress? reading;
  final others = <String, ImportProgress>{};
  final owedBatches = <String>{};
  bool retryClears = true;
  final changes = StreamController<ImportProgress>.broadcast(sync: true);
  final calls = <String>[];
  Completer<void>? hold;
  Object? fail;

  @override
  Stream<ImportProgress> get progress => changes.stream;
  @override
  ImportProgress? current(String batchId) =>
      reading?.batchId == batchId ? reading : others[batchId];
  @override
  bool cleanupOwed(String batchId) => owedBatches.contains(batchId);

  set owed(bool value) =>
      value ? owedBatches.add('b1') : owedBatches.remove('b1');

  Future<void> close() => changes.close();

  Future<void> _act(String name) async {
    calls.add(name);
    await hold?.future;
    if (fail != null) throw fail!;
  }

  @override
  Future<void> cancel(String batchId) => _act('cancel');
  @override
  Future<void> resume(String batchId) => _act('resume');
  @override
  Future<void> retryCleanup(String batchId) async {
    await _act('retry:$batchId');
    if (retryClears) owedBatches.remove(batchId);
  }
}

ImportProgress at(
  ImportPhase phase, {
  int total = 3,
  int settled = 0,
  int leftOut = 0,
  String? pausedFor,
  String batch = 'b1',
}) => ImportProgress(
  batchId: batch,
  phase: phase,
  total: total,
  settled: settled,
  leftOut: leftOut,
  pausedFor: pausedFor,
);

final cancel = find.byKey(const ValueKey('import-cancel'));
final resume = find.byKey(const ValueKey('import-resume'));
final retry = find.byKey(const ValueKey('import-retry'));

final batch = ValueNotifier<String>('b1');

Future<void> mount(
  WidgetTester tester,
  ScriptedSource source, {
  ThemeData? theme,
  double scale = 1,
  TextDirection dir = TextDirection.ltr,
}) async {
  tester.view.physicalSize = const Size(420, 1200);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  addTearDown(source.close);
  batch.value = 'b1';
  await tester.pumpWidget(
    MaterialApp(
      theme: theme ?? StubeTheme.light(),
      builder: (context, child) => Directionality(
        textDirection: dir,
        child: MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(scale)),
          child: child!,
        ),
      ),
      home: Scaffold(
        body: ValueListenableBuilder<String>(
          valueListenable: batch,
          builder: (_, id, _) => ImportProgressRow(source: source, batchId: id),
        ),
      ),
    ),
  );
}

/// Every word on screen: the texts and the semantics labels.
String everything(WidgetTester tester) {
  final words = <String>[
    for (final t in tester.widgetList<Text>(find.byType(Text)))
      t.data ?? t.textSpan?.toPlainText() ?? '',
  ];
  void walk(SemanticsNode node) {
    words.add(node.getSemanticsData().label);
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

/// Taps Cancel on a source that throws [secret] and settles the frame.
Future<void> cancelThatThrows(
  WidgetTester tester,
  ScriptedSource source,
) async {
  source.fail = StateError('boom /data/IMG_0042.jpg token=abc');
  await tester.tap(cancel);
  await tester.pump();
  expect(tester.takeException(), isA<StateError>());
}

void main() {
  group('every phase says only what the engine reported', () {
    final cases = <(String, ImportProgress, List<String>, List<Finder>)>[
      ('queued', at(ImportPhase.queued), ['Waiting for the earlier'], [cancel]),
      ('preparing', at(ImportPhase.preparing), ['Preparing'], [cancel]),
      ('planning', at(ImportPhase.planning), ['Checking what'], [cancel]),
      (
        'sending',
        at(ImportPhase.sending, settled: 1),
        ['Uploading', '1 of 3 added'],
        [cancel],
      ),
      (
        'sending, every file settled but not yet done',
        at(ImportPhase.sending, settled: 3),
        ['Uploading', '3 of 3 added'],
        [cancel],
      ),
      (
        'paused',
        at(ImportPhase.paused, settled: 1, pausedFor: 'offline'),
        ['Paused', 'Waiting for a connection.', '1 of 3 added'],
        [resume, cancel],
      ),
      (
        'done',
        at(ImportPhase.done, settled: 3),
        ['Done', '3 of 3 added'],
        <Finder>[],
      ),
      (
        'done, some left out',
        at(ImportPhase.done, settled: 3, leftOut: 2),
        ['Done', '1 of 3 added', '2 left out'],
        <Finder>[],
      ),
      (
        'cancelled part way',
        at(ImportPhase.cancelled, settled: 2),
        ['Cancelled', '2 of 3 added before you stopped'],
        <Finder>[],
      ),
      (
        'cancelled before anything',
        at(ImportPhase.cancelled),
        ['Cancelled', 'Nothing had been added'],
        <Finder>[],
      ),
    ];
    for (final (name, reading, words, buttons) in cases) {
      testWidgets(name, (tester) async {
        await mount(tester, ScriptedSource(reading));

        for (final w in words) {
          expect(find.textContaining(w), findsWidgets, reason: w);
        }
        for (final b in [cancel, resume, retry]) {
          expect(
            b,
            buttons.contains(b) ? findsOneWidget : findsNothing,
            reason: '$name: $b',
          );
        }
        if (reading.phase != ImportPhase.done) {
          expect(find.textContaining('Done'), findsNothing);
        }
      });
    }

    testWidgets('nothing is shown for a batch the engine does not know', (
      tester,
    ) async {
      await mount(tester, ScriptedSource(null));

      expect(find.byType(Text), findsNothing);
    });

    testWidgets('another batch changes nothing; this one does', (tester) async {
      final source = ScriptedSource(at(ImportPhase.preparing));
      await mount(tester, source);

      source.changes.add(at(ImportPhase.done, settled: 3, batch: 'b2'));
      await tester.pump();
      expect(find.textContaining('Preparing'), findsOneWidget);

      source.changes.add(at(ImportPhase.sending, settled: 1));
      await tester.pump();
      expect(find.textContaining('Uploading'), findsOneWidget);
    });
  });

  group('a pause says why in fixed words', () {
    testWidgets('no reason code, path or "done" ever reaches the screen', (
      tester,
    ) async {
      const reasons = [
        'offline',
        'roaming',
        'waiting_for_wifi',
        'account_mismatch',
        'household_mismatch',
        'access',
        'auth_retry',
        'unavailable',
        'unreadable',
        'waiting_asset',
        'not_added_to_album',
        'adding_to_album',
        'something_new',
        null,
      ];
      for (final reason in reasons) {
        final words = ImportRowWords.pause(reason);
        expect(words, isNotEmpty);
        expect(words, isNot(contains('_')), reason: '$reason');
        expect(words, isNot(contains('/')), reason: '$reason');
        expect(words.toLowerCase(), isNot(contains('done')), reason: '$reason');
        expect(words, isNot(contains('added to your library')));
      }
      expect(ImportRowWords.pause('offline'), 'Waiting for a connection.');
      expect(ImportRowWords.pause('waiting_for_wifi'), 'Waiting for Wi-Fi.');
      expect(
        ImportRowWords.pause('roaming'),
        'Waiting for a connection that is allowed.',
      );
      expect(
        ImportRowWords.pause('something_new'),
        'Resume to try again.',
        reason: 'an unknown reason is not guessed at',
      );
    });
  });

  group('owed cleanup is never reported clean', () {
    for (final phase in [ImportPhase.done, ImportPhase.cancelled]) {
      testWidgets('after $phase the copies are still owed', (tester) async {
        final source = ScriptedSource(at(phase, settled: 3))..owed = true;
        await mount(tester, source);

        expect(
          find.textContaining("Couldn't remove temporary copies"),
          findsOne,
        );
        expect(retry, findsOneWidget);
        await tester.tap(retry);
        await tester.pump();
        expect(source.calls, ['retry:b1']);
      });
    }

    testWidgets('a clean end offers no retry', (tester) async {
      await mount(tester, ScriptedSource(at(ImportPhase.done, settled: 3)));

      expect(retry, findsNothing);
      expect(find.textContaining("Couldn't"), findsNothing);
    });
  });

  group('a row owns its batch and its source', () {
    Finder inRow(String batch, Finder f) =>
        find.descendant(of: find.byKey(ValueKey('row-$batch')), matching: f);

    testWidgets('retry clears its own batch only; the other row stays pending '
        'and a removal that failed is not shown clean', (tester) async {
      final source = ScriptedSource(at(ImportPhase.done, settled: 3))
        ..others['b2'] = at(ImportPhase.done, settled: 3, batch: 'b2')
        ..owedBatches.addAll(['b1', 'b2']);
      tester.view
        ..physicalSize = const Size(420, 1200)
        ..devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      addTearDown(source.close);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: Scaffold(
            body: Column(
              children: [
                for (final id in ['b1', 'b2'])
                  ImportProgressRow(
                    key: ValueKey('row-$id'),
                    source: source,
                    batchId: id,
                  ),
              ],
            ),
          ),
        ),
      );
      final pending = find.textContaining("Couldn't remove temporary copies");
      expect(pending, findsNWidgets(2));

      await tester.tap(inRow('b1', retry));
      await tester.pump();
      expect(source.calls, ['retry:b1']);
      expect(inRow('b1', pending), findsNothing);
      expect(inRow('b2', pending), findsOneWidget);

      source.retryClears = false;
      await tester.tap(inRow('b2', retry));
      await tester.pump();
      expect(source.calls, ['retry:b1', 'retry:b2']);
      expect(inRow('b2', pending), findsOneWidget);
    });

    testWidgets('a new source for the same batch starts the row afresh, an '
        'equal one does not', (tester) async {
      final first = ScriptedSource(at(ImportPhase.sending, settled: 1));
      final second = ScriptedSource(at(ImportPhase.sending, settled: 1));
      final shown = ValueNotifier<ScriptedSource>(first);
      addTearDown(first.close);
      addTearDown(second.close);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: Scaffold(
            body: ValueListenableBuilder<ScriptedSource>(
              valueListenable: shown,
              builder: (_, source, _) =>
                  ImportProgressRow(source: source, batchId: 'b1'),
            ),
          ),
        ),
      );
      await cancelThatThrows(tester, first);
      expect(find.textContaining("Couldn't cancel"), findsOneWidget);

      shown.value = first;
      await tester.pump();
      expect(find.textContaining("Couldn't cancel"), findsOneWidget);

      shown.value = second;
      await tester.pump();
      expect(find.textContaining("Couldn't cancel"), findsNothing);
      expect(find.text('Cancel'), findsOneWidget);
    });
  });

  group('the buttons reach the source once per tap', () {
    testWidgets('Cancel: taps at once make one call and say Cancelling', (
      tester,
    ) async {
      final source = ScriptedSource(at(ImportPhase.sending, settled: 1))
        ..hold = Completer<void>();
      await mount(tester, source);

      await tester.tap(cancel);
      await tester.tap(cancel, warnIfMissed: false);
      await tester.pump();

      expect(source.calls, ['cancel']);
      expect(find.textContaining('Cancelling'), findsOneWidget);
      expect(tester.widget<TextButton>(cancel).onPressed, isNull);
      source.hold!.complete();
      await tester.pump();
    });

    testWidgets('Resume: taps at once make one call', (tester) async {
      final source = ScriptedSource(
        at(ImportPhase.paused, pausedFor: 'offline'),
      )..hold = Completer<void>();
      await mount(tester, source);

      await tester.tap(resume);
      await tester.tap(resume, warnIfMissed: false);
      await tester.pump();

      expect(source.calls, ['resume']);
      source.hold!.complete();
      await tester.pump();
    });
  });

  group('a Cancel that throws', () {
    testWidgets('says so in fixed words, announces it and offers a retry', (
      tester,
    ) async {
      final handle = tester.ensureSemantics();
      final source = ScriptedSource(at(ImportPhase.sending, settled: 1));
      await mount(tester, source);

      await cancelThatThrows(tester, source);

      expect(find.textContaining("Couldn't cancel"), findsOneWidget);
      expect(find.text('Cancel again'), findsOneWidget);
      expect(tester.widget<TextButton>(cancel).onPressed, isNotNull);
      expect(
        find.textContaining('Uploading'),
        findsOneWidget,
        reason:
            'no '
            'success is shown for a call that threw',
      );
      for (final no in ['Cancelled', 'Cancelling', 'Done']) {
        expect(find.textContaining(no), findsNothing, reason: no);
      }
      final text = everything(tester);
      for (final raw in ['boom', 'IMG_0042', '/data', 'token', 'StateError']) {
        expect(text, isNot(contains(raw)), reason: text);
      }
      final live = tester.getSemantics(find.textContaining("Couldn't cancel"));
      expect(live.label, contains("Couldn't cancel"));
      var node = live;
      var announced = false;
      for (var i = 0; i < 6 && !announced; i++) {
        announced = node.getSemanticsData().flagsCollection.isLiveRegion;
        node = node.parent ?? node;
      }
      expect(announced, isTrue, reason: 'the failure is a live region');
      handle.dispose();
    });

    testWidgets('is one request while in flight and one more per retry', (
      tester,
    ) async {
      final source = ScriptedSource(at(ImportPhase.sending, settled: 1))
        ..hold = Completer<void>()
        ..fail = StateError('boom');
      await mount(tester, source);

      await tester.tap(cancel);
      await tester.tap(cancel, warnIfMissed: false);
      await tester.pump();
      expect(source.calls, ['cancel'], reason: 'in flight: one request');
      expect(tester.widget<TextButton>(cancel).onPressed, isNull);

      source.hold!.complete();
      await tester.pump();
      expect(tester.takeException(), isA<StateError>());
      expect(source.calls, ['cancel']);

      source
        ..hold = null
        ..fail = null;
      await tester.tap(cancel);
      await tester.tap(cancel, warnIfMissed: false);
      await tester.pump();
      expect(source.calls, ['cancel', 'cancel'], reason: 'one more, not two');
      expect(find.textContaining("Couldn't cancel"), findsNothing);
      expect(find.textContaining('Cancelling'), findsOneWidget);
    });

    testWidgets('is gone when the state moves on or the row shows another '
        'batch, and a late answer of the old batch changes nothing', (
      tester,
    ) async {
      final source = ScriptedSource(at(ImportPhase.sending, settled: 1))
        ..others['b2'] = at(ImportPhase.sending, batch: 'b2');
      await mount(tester, source);
      await cancelThatThrows(tester, source);

      source.changes.add(at(ImportPhase.sending, settled: 2));
      await tester.pump();
      expect(find.textContaining("Couldn't cancel"), findsNothing);
      expect(find.text('Cancel'), findsOneWidget);

      await cancelThatThrows(tester, source);
      batch.value = 'b2';
      await tester.pump();
      expect(find.textContaining("Couldn't cancel"), findsNothing);
      expect(find.text('Cancel'), findsOneWidget);
      expect(tester.widget<TextButton>(cancel).onPressed, isNotNull);

      source
        ..hold = Completer<void>()
        ..fail = StateError('late');
      batch.value = 'b1';
      await tester.pump();
      await tester.tap(cancel);
      await tester.pump();
      batch.value = 'b2';
      await tester.pump();
      source.hold!.complete();
      await tester.pump();
      expect(tester.takeException(), isA<StateError>());
      expect(find.textContaining("Couldn't cancel"), findsNothing);
      expect(tester.widget<TextButton>(cancel).onPressed, isNotNull);
    });

    testWidgets('after the batch ended meanwhile shows what is true and no '
        'retry', (tester) async {
      for (final end in [
        at(ImportPhase.done, settled: 3),
        at(ImportPhase.cancelled, settled: 1),
      ]) {
        final source = ScriptedSource(at(ImportPhase.sending, settled: 1));
        await mount(tester, source);
        await cancelThatThrows(tester, source);

        source.changes.add(end);
        await tester.pump();

        expect(find.textContaining("Couldn't cancel"), findsNothing);
        expect(cancel, findsNothing);
        expect(
          find.textContaining(
            end.phase == ImportPhase.done ? 'Done' : 'Cancelled',
          ),
          findsOneWidget,
        );
      }
    });

    testWidgets('that throws after the batch ended meanwhile shows no failure '
        'and no retry', (tester) async {
      final source = ScriptedSource(at(ImportPhase.sending, settled: 1))
        ..hold = Completer<void>()
        ..fail = StateError('boom');
      await mount(tester, source);

      await tester.tap(cancel);
      await tester.pump();
      source.changes.add(at(ImportPhase.done, settled: 3));
      source.hold!.complete();
      await tester.pump();

      expect(tester.takeException(), isA<StateError>());
      expect(find.textContaining("Couldn't cancel"), findsNothing);
      expect(find.textContaining('Done'), findsOneWidget);
      expect(cancel, findsNothing);
    });

    testWidgets('a cancel that went through is not "Cancelling" for a batch '
        'the engine says is done', (tester) async {
      final source = ScriptedSource(at(ImportPhase.sending, settled: 1));
      await mount(tester, source);

      await tester.tap(cancel);
      await tester.pump();
      source.changes.add(at(ImportPhase.done, settled: 3));
      await tester.pump();

      expect(find.textContaining('Done'), findsOneWidget);
      expect(find.textContaining('Cancelling'), findsNothing);
    });

    for (final theme in {
      'Day': StubeTheme.light(),
      'Evening': StubeTheme.dark(),
    }.entries) {
      for (final dir in TextDirection.values) {
        testWidgets('${theme.key}, ${dir.name}, text scale 2.0: the failure '
            'and its retry fit', (tester) async {
          final source = ScriptedSource(at(ImportPhase.sending, settled: 1));
          await mount(tester, source, theme: theme.value, scale: 2, dir: dir);
          await cancelThatThrows(tester, source);

          expect(tester.takeException(), isNull);
          expect(find.textContaining("Couldn't cancel"), findsOneWidget);
          final box = tester.getRect(cancel);
          expect(box.left, greaterThanOrEqualTo(0));
          expect(box.right, lessThanOrEqualTo(420));
          expect(box.height, greaterThanOrEqualTo(kMinInteractiveDimension));
        });
      }
    }
  });

  group('the row is readable and reachable', () {
    testWidgets('a change is announced and every button is a full target', (
      tester,
    ) async {
      final handle = tester.ensureSemantics();
      final source = ScriptedSource(
        at(ImportPhase.paused, pausedFor: 'offline'),
      )..owed = true;
      await mount(tester, source);

      final live = tester.getSemantics(find.textContaining('Paused'));
      expect(live.label, contains('Paused'));
      var node = tester.getSemantics(find.textContaining('Paused'));
      var announced = false;
      for (var i = 0; i < 6 && !announced; i++) {
        announced = node.getSemanticsData().flagsCollection.isLiveRegion;
        node = node.parent ?? node;
      }
      expect(announced, isTrue, reason: 'the row is a live region');
      for (final b in [cancel, resume, retry]) {
        final size = tester.getSize(b);
        expect(size.height, greaterThanOrEqualTo(kMinInteractiveDimension));
        expect(size.width, greaterThanOrEqualTo(kMinInteractiveDimension));
      }
      handle.dispose();
    });

    for (final theme in {
      'Day': StubeTheme.light(),
      'Evening': StubeTheme.dark(),
    }.entries) {
      for (final dir in TextDirection.values) {
        testWidgets('${theme.key}, ${dir.name}, text scale 2.0 shows every '
            'word and button without overflow', (tester) async {
          final source = ScriptedSource(
            at(
              ImportPhase.paused,
              settled: 2,
              leftOut: 1,
              pausedFor: 'offline',
            ),
          )..owed = true;
          await mount(tester, source, theme: theme.value, scale: 2, dir: dir);

          expect(tester.takeException(), isNull);
          expect(find.textContaining('Paused'), findsOneWidget);
          expect(find.textContaining('1 left out'), findsOneWidget);
          for (final b in [cancel, resume, retry]) {
            expect(b, findsOneWidget);
            final box = tester.getRect(b);
            expect(box.left, greaterThanOrEqualTo(0));
            expect(box.right, lessThanOrEqualTo(420));
          }
        });
      }
    }
  });

  test('no screen or route constructs the row, the engine or the gate yet', () {
    final owners = <String>[];
    for (final f in Directory('lib').listSync(recursive: true)) {
      if (f is! File || !f.path.endsWith('.dart')) continue;
      if (f.path.startsWith('lib/import/')) continue;
      if (RegExp(
        r'\b(ImportProgressRow|ImportRowSource\.of|ForegroundImport)\(',
      ).hasMatch(f.readAsStringSync())) {
        owners.add(f.path);
      }
    }
    expect(owners, isEmpty);
  });
}
