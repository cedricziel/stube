// The import queue screen (task 4.4): the signed-in account's batches as progress
// rows, over a scripted source. What the screen says when there is nothing, that it
// shows one account's batches and nothing of the account before it, and that the
// row's own buttons keep reaching the engine once.

import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_progress_row.dart';
import 'package:photos/import/import_queue.dart' show ImportAccountClosing;
import 'package:photos/import/import_queue_screen.dart';
import 'package:stube_ui/stube_ui.dart';

import 'row_source_support.dart';

final source = ValueNotifier<ImportQueueSource?>(null);
final retryQueue = find.byKey(const ValueKey('import-queue-retry'));

Future<void> mount(
  WidgetTester tester,
  ImportQueueSource? first, {
  ThemeData? theme,
  double scale = 1,
  TextDirection dir = TextDirection.ltr,
}) async {
  tester.view
    ..physicalSize = const Size(420, 1400)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  source.value = first;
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
      home: ValueListenableBuilder<ImportQueueSource?>(
        valueListenable: source,
        builder: (_, value, _) => ImportQueueScreen(source: value),
      ),
    ),
  );
}

ImportProgress b(
  String id,
  ImportPhase phase, {
  int total = 3,
  int settled = 0,
  int leftOut = 0,
  String? pausedFor,
}) => at(
  phase,
  total: total,
  settled: settled,
  leftOut: leftOut,
  pausedFor: pausedFor,
  batch: id,
);

Key rowKey(String name, String batch) =>
    ImportQueueRowKey(ScriptedQueue.named[name]!, batch);

Finder inRow(String name, String batch, Finder f) =>
    find.descendant(of: find.byKey(rowKey(name, batch)), matching: f);

void main() {
  final sources = <ScriptedQueue>[];
  ScriptedQueue make(
    String account,
    Map<String, ImportProgress> at, {
    String household = 'h1',
    String server = 'https://home.example',
  }) {
    final q = ScriptedQueue(account, at.keys.toList(), at, server, household);
    sources.add(q);
    return q;
  }

  tearDown(() async {
    for (final q in sources) {
      await q.close();
    }
    sources.clear();
    ScriptedQueue.named.clear();
  });

  group('what the screen says with nothing to show', () {
    testWidgets('before the first read it says it is reading', (tester) async {
      final q = ScriptedQueue('a', null);
      sources.add(q);
      await mount(tester, q);

      expect(find.text('Reading your shared photos'), findsOneWidget);
      expect(find.text('No imports'), findsNothing);
      q.lists.add(['b1']);
      q.rows.others['b1'] = b('b1', ImportPhase.preparing);
      await tester.pump();
      expect(find.text('Reading your shared photos'), findsNothing);
    });

    testWidgets('an empty queue says there is nothing to show, never that all '
        'is done', (tester) async {
      await mount(tester, make('a', {}));

      expect(find.text('No imports'), findsOneWidget);
      expect(
        find.textContaining('are listed here while they import'),
        findsOneWidget,
      );
      for (final claim in ['Done', 'done', 'All', 'complete', 'added']) {
        expect(find.textContaining(claim), findsNothing, reason: claim);
      }
      expect(find.byType(ImportProgressRow), findsNothing);
    });

    testWidgets('with no account it says so and shows no import', (
      tester,
    ) async {
      await mount(tester, null);

      expect(find.text('No account is open'), findsOneWidget);
      expect(find.byType(ImportProgressRow), findsNothing);
      expect(find.text('No imports'), findsNothing);
    });
  });

  testWidgets(
    'status_note_reflects_background_availability',
    (tester) async {
      final shares = {
        'going': b('going', ImportPhase.sending),
        'wifi': at(
          ImportPhase.paused,
          pausedFor: 'waiting_for_wifi',
          goesOnByItself: true,
          batch: 'wifi',
        ),
        'held': b('held', ImportPhase.paused, pausedFor: 'held'),
        'done': b('done', ImportPhase.done, settled: 3),
        'stopped': b('stopped', ImportPhase.cancelled),
      };
      await mount(tester, make('a', shares));

      final opened = find.text(
        'If you leave Stube Photos, this continues when you open it again.',
      );
      final leaves = find.text('This goes on when you leave Stube Photos.');
      // Android goes on with a share by itself, a waiting one too; an iPhone when it is opened.
      final android = defaultTargetPlatform == TargetPlatform.android;
      for (final id in ['going', 'wifi']) {
        expect(
          inRow('a', id, leaves),
          android ? findsOneWidget : findsNothing,
          reason: id,
        );
        expect(
          inRow('a', id, opened),
          android ? findsNothing : findsOneWidget,
          reason: id,
        );
      }
      for (final id in ['held', 'done', 'stopped']) {
        expect(inRow('a', id, opened), findsNothing, reason: id);
        expect(inRow('a', id, leaves), findsNothing, reason: id);
      }
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.android,
      TargetPlatform.iOS,
    }),
  );

  group('what cannot be read is not called empty', () {
    final unavailable = find.text("Couldn't read your shared photos");
    final stale = find.textContaining("Couldn't update your shared photos");

    testWidgets('a first read that fails says it cannot read, offers a retry '
        'and never says "No imports"; the retry brings the rows', (
      tester,
    ) async {
      final handle = tester.ensureSemantics();
      final q = ScriptedQueue('a', null);
      sources.add(q);
      await mount(tester, q);

      q.lists.addError(StateError('boom /data/x'));
      await tester.pump();

      expect(unavailable, findsOneWidget);
      expect(find.text('No imports'), findsNothing);
      expect(find.byType(ImportProgressRow), findsNothing);
      expect(find.textContaining('boom'), findsNothing);
      var node = tester.getSemantics(unavailable);
      var announced = false;
      for (var i = 0; i < 8 && !announced; i++) {
        announced = node.getSemanticsData().flagsCollection.isLiveRegion;
        node = node.parent ?? node;
      }
      expect(announced, isTrue, reason: 'a live region');
      expect(
        tester.getSize(retryQueue).height,
        greaterThanOrEqualTo(kMinInteractiveDimension),
      );

      q
        ..rows.others['b1'] = b('b1', ImportPhase.preparing)
        ..reloadResult = ['b1'];
      await tester.tap(retryQueue);
      await tester.pump();

      expect(q.reloads, 1);
      expect(unavailable, findsNothing);
      expect(find.byType(ImportProgressRow), findsOneWidget);
      handle.dispose();
    });

    testWidgets('a failure after an empty list is not "No imports" either', (
      tester,
    ) async {
      final q = make('a', {});
      await mount(tester, q);
      expect(find.text('No imports'), findsOneWidget);

      q.lists.addError(StateError('boom'));
      await tester.pump();

      expect(find.text('No imports'), findsNothing);
      expect(unavailable, findsOneWidget);
      expect(retryQueue, findsOneWidget);
    });

    testWidgets('a failure after rows keeps them, says they may be out of '
        'date, and a retry updates or keeps saying so', (tester) async {
      final q = make('a', {'b1': b('b1', ImportPhase.sending, settled: 1)});
      await mount(tester, q);

      q.lists.addError(StateError('boom'));
      await tester.pump();
      expect(find.byType(ImportProgressRow), findsOneWidget);
      expect(stale, findsOneWidget);
      expect(find.text('No imports'), findsNothing);

      q.reloadFails = StateError('still');
      await tester.tap(retryQueue);
      await tester.pump();
      expect(q.reloads, 1);
      expect(stale, findsOneWidget);
      expect(find.byType(ImportProgressRow), findsOneWidget);
      expect(find.textContaining('still'), findsNothing);

      q
        ..reloadFails = null
        ..rows.others['b2'] = b('b2', ImportPhase.preparing)
        ..reloadResult = ['b1', 'b2'];
      await tester.tap(retryQueue);
      await tester.pump();
      expect(stale, findsNothing);
      expect(find.byType(ImportProgressRow), findsNWidgets(2));
    });

    testWidgets('a good list after a failure clears it', (tester) async {
      final q = make('a', {'b1': b('b1', ImportPhase.sending, settled: 1)});
      await mount(tester, q);
      q.lists.addError(StateError('boom'));
      await tester.pump();
      expect(stale, findsOneWidget);

      q.lists.add(['b1']);
      await tester.pump();

      expect(stale, findsNothing);
      expect(retryQueue, findsNothing);
    });

    testWidgets('a retry is one read however often it is tapped', (
      tester,
    ) async {
      final q = ScriptedQueue('a', null);
      sources.add(q);
      await mount(tester, q);
      q.lists.addError(StateError('boom'));
      await tester.pump();
      q
        ..reloadHold = Completer<void>()
        ..reloadResult = [];

      await tester.tap(retryQueue);
      await tester.tap(retryQueue, warnIfMissed: false);
      await tester.pump();
      expect(q.reloads, 1);
      expect(find.text('Trying again'), findsOneWidget);
      expect(tester.widget<TextButton>(retryQueue).onPressed, isNull);

      q.reloadHold!.complete();
      await tester.pump();
      expect(find.text('No imports'), findsOneWidget);
    });
  });

  group('a slow reload does not overwrite newer data', () {
    Future<ScriptedQueue> failedThenRetrying(WidgetTester tester) async {
      final q = ScriptedQueue('a', null, {'b1': b('b1', ImportPhase.sending)});
      sources.add(q);
      await mount(tester, q);
      q.lists.addError(StateError('boom'));
      await tester.pump();
      q.reloadHold = Completer<void>();
      await tester.tap(retryQueue);
      await tester.pump();
      expect(find.text('Trying again'), findsOneWidget);
      // The live list answers while the reload is still out.
      q.lists.add(['b1']);
      await tester.pump();
      expect(find.byType(ImportProgressRow), findsOneWidget);
      return q;
    }

    void expectFresh(WidgetTester tester) {
      expect(find.byType(ImportProgressRow), findsOneWidget);
      expect(find.text('No imports'), findsNothing);
      expect(find.textContaining("Couldn't"), findsNothing);
    }

    testWidgets('an older empty answer does not empty the fresh rows', (
      tester,
    ) async {
      final q = await failedThenRetrying(tester);
      q.reloadResult = [];

      q.reloadHold!.complete();
      await tester.pump();

      expectFresh(tester);
      // The retry is not in flight any more: a later failure offers it again.
      q.lists.addError(StateError('later'));
      await tester.pump();
      expect(find.text('Try again'), findsOneWidget);
      expect(tester.widget<TextButton>(retryQueue).onPressed, isNotNull);
      expect(find.byType(ImportProgressRow), findsOneWidget);
    });

    testWidgets('an older failure does not mark the fresh rows unreadable', (
      tester,
    ) async {
      final q = await failedThenRetrying(tester);
      q.reloadFails = StateError('old');

      q.reloadHold!.complete();
      await tester.pump();

      expectFresh(tester);
      q.lists.addError(StateError('later'));
      await tester.pump();
      expect(find.text('Try again'), findsOneWidget);
      expect(tester.widget<TextButton>(retryQueue).onPressed, isNotNull);
    });

    testWidgets('a failure the source reports meanwhile is newer than the '
        'reload that was out', (tester) async {
      final q = ScriptedQueue('a', null, {'b1': b('b1', ImportPhase.sending)});
      sources.add(q);
      await mount(tester, q);
      q.lists.addError(StateError('boom'));
      await tester.pump();
      q.reloadHold = Completer<void>();
      await tester.tap(retryQueue);
      await tester.pump();
      q.lists.addError(StateError('newer'));
      await tester.pump();
      q.reloadResult = ['b1'];

      q.reloadHold!.complete();
      await tester.pump();

      expect(find.byType(ImportProgressRow), findsNothing);
      expect(find.text("Couldn't read your shared photos"), findsOneWidget);
      expect(tester.widget<TextButton>(retryQueue).onPressed, isNotNull);
    });

    testWidgets('a reload with nothing newer in between still applies', (
      tester,
    ) async {
      final q = ScriptedQueue('a', null, {'b1': b('b1', ImportPhase.sending)});
      sources.add(q);
      await mount(tester, q);
      q.lists.addError(StateError('boom'));
      await tester.pump();
      q
        ..reloadHold = Completer<void>()
        ..reloadResult = ['b1'];
      await tester.tap(retryQueue);
      await tester.pump();

      q.reloadHold!.complete();
      await tester.pump();

      expectFresh(tester);
    });

    testWidgets('a retry after a dropped answer is usable and reads once', (
      tester,
    ) async {
      final q = await failedThenRetrying(tester);
      q.reloadResult = [];
      q.reloadHold!.complete();
      await tester.pump();
      expectFresh(tester);
      final before = q.reloads;

      q.lists.addError(StateError('later'));
      await tester.pump();
      q
        ..reloadHold = null
        ..reloadResult = ['b1'];
      await tester.tap(retryQueue);
      await tester.pump();

      expect(q.reloads, before + 1);
      expectFresh(tester);
    });

    testWidgets('a reload with nothing newer in between still says empty', (
      tester,
    ) async {
      final q = ScriptedQueue('a', null, {'b1': b('b1', ImportPhase.sending)});
      sources.add(q);
      await mount(tester, q);
      q.lists.addError(StateError('boom'));
      await tester.pump();
      q
        ..reloadHold = Completer<void>()
        ..reloadResult = [];
      await tester.tap(retryQueue);
      await tester.pump();

      q.reloadHold!.complete();
      await tester.pump();

      expect(find.text('No imports'), findsOneWidget);
    });

    testWidgets('a reload with nothing newer in between still fails', (
      tester,
    ) async {
      final q = ScriptedQueue('a', null, {'b1': b('b1', ImportPhase.sending)});
      sources.add(q);
      await mount(tester, q);
      q.lists.addError(StateError('boom'));
      await tester.pump();
      q
        ..reloadHold = Completer<void>()
        ..reloadFails = StateError('again');
      await tester.tap(retryQueue);
      await tester.pump();

      q.reloadHold!.complete();
      await tester.pump();

      expect(find.text("Couldn't read your shared photos"), findsOneWidget);
      expect(tester.widget<TextButton>(retryQueue).onPressed, isNotNull);
    });
  });

  group('the rows are the account\'s batches', () {
    testWidgets('each batch once, in the order given, as the shared row', (
      tester,
    ) async {
      final q = make('a', {
        'b1': b('b1', ImportPhase.sending, settled: 1),
        'b2': b('b2', ImportPhase.done, settled: 3),
      });
      q.batches = ['b1', 'b2', 'b1'];
      await mount(tester, q);

      expect(find.byType(ImportProgressRow), findsNWidgets(2));
      final top = tester.getTopLeft(find.byKey(rowKey('a', 'b1'))).dy;
      expect(
        tester.getTopLeft(find.byKey(rowKey('a', 'b2'))).dy,
        greaterThan(top),
      );
      expect(inRow('a', 'b1', find.textContaining('Uploading')), findsOne);
      expect(inRow('a', 'b2', find.textContaining('Done')), findsOne);
    });

    testWidgets('a list change adds and removes rows; a rebuild with the same '
        'source neither duplicates nor resets a row mid-cancel', (
      tester,
    ) async {
      final q = make('a', {'b1': b('b1', ImportPhase.sending, settled: 1)});
      q.rows.hold = Completer<void>();
      await mount(tester, q);
      await tester.tap(inRow('a', 'b1', cancel));
      await tester.pump();
      expect(find.textContaining('Cancelling'), findsOneWidget);

      source.value = q;
      await tester.pump();
      q.rows.others['b2'] = b('b2', ImportPhase.preparing);
      q.lists.add(['b1', 'b2']);
      await tester.pump();

      expect(find.byType(ImportProgressRow), findsNWidgets(2));
      expect(find.textContaining('Cancelling'), findsOneWidget);
      expect(q.rows.calls, ['cancel']);
      q.lists.add(['b2']);
      await tester.pump();
      expect(find.byType(ImportProgressRow), findsOneWidget);
      expect(inRow('a', 'b2', find.textContaining('Preparing')), findsOne);
      q.rows.hold!.complete();
      await tester.pump();
    });
  });

  group('one account at a time', () {
    testWidgets('an account switch replaces the rows and drops the first '
        'account\'s cancel, failure and cleanup state, even for the same batch '
        'id', (tester) async {
      final a = make('a', {'b1': b('b1', ImportPhase.sending, settled: 1)});
      a.rows.owedBatches.add('b1');
      final other = make('other', {'b1': b('b1', ImportPhase.sending)});
      await mount(tester, a);
      a.rows.fail = StateError('boom');
      await tester.tap(inRow('a', 'b1', cancel));
      await tester.pump();
      expect(tester.takeException(), isA<StateError>());
      expect(find.textContaining("Couldn't cancel"), findsOneWidget);
      expect(find.textContaining("Couldn't remove temporary"), findsOneWidget);

      source.value = other;
      await tester.pump();

      expect(find.textContaining("Couldn't cancel"), findsNothing);
      expect(find.textContaining("Couldn't remove temporary"), findsNothing);
      expect(find.byKey(rowKey('a', 'b1')), findsNothing);
      expect(find.byKey(rowKey('other', 'b1')), findsOneWidget);
      expect(find.text('Cancel'), findsOneWidget);
      expect(tester.widget<TextButton>(cancel).onPressed, isNotNull);
      expect(find.textContaining('0 of 3 added'), findsOneWidget);
    });

    testWidgets('a binding that ends clears its rows and offers no stale '
        'cancel', (tester) async {
      final q = make('a', {'b1': b('b1', ImportPhase.sending)});
      await mount(tester, q);
      expect(find.byType(ImportProgressRow), findsOneWidget);
      expect(cancel, findsOneWidget);

      q.lists.addError(const ImportAccountClosing());
      await tester.pump();

      expect(find.byType(ImportProgressRow), findsNothing);
      expect(cancel, findsNothing);
      expect(find.text('No imports'), findsNothing);
      expect(find.text("Couldn't read your shared photos"), findsOneWidget);
      // A retry of an ended binding stays unreadable and shows no old row.
      q.reloadFails = const ImportAccountClosing();
      await tester.tap(find.byKey(const ValueKey('import-queue-retry')));
      await tester.pump();
      expect(find.byType(ImportProgressRow), findsNothing);
      expect(find.text("Couldn't read your shared photos"), findsOneWidget);
    });

    testWidgets('an ordinary failure keeps the rows and their Cancel, and a '
        'retry that finds the binding over takes both away', (tester) async {
      final q = make('a', {'b1': b('b1', ImportPhase.sending)});
      await mount(tester, q);
      expect(cancel, findsOneWidget);

      // An ordinary failure: what is known stays, said to be out of date.
      q.lists.addError(StateError('disk'));
      await tester.pump();
      expect(find.byType(ImportProgressRow), findsOneWidget);
      expect(cancel, findsOneWidget);
      expect(find.textContaining('may be out of date'), findsOneWidget);

      // The retry learns the binding is over: not a failure to keep rows through.
      q.reloadFails = const ImportAccountClosing();
      await tester.tap(retryQueue);
      await tester.pump();

      expect(find.byType(ImportProgressRow), findsNothing);
      expect(cancel, findsNothing);
      expect(find.text('No imports'), findsNothing);
      expect(find.textContaining('may be out of date'), findsNothing);
      expect(find.text("Couldn't read your shared photos"), findsOneWidget);
    });

    testWidgets('what the first account says late is dropped: a list, a '
        'reading and an answer to its cancel', (tester) async {
      final a = make('a', {'b1': b('b1', ImportPhase.sending, settled: 1)});
      final other = make('other', {'c1': b('c1', ImportPhase.preparing)});
      a.rows.hold = Completer<void>();
      await mount(tester, a);
      await tester.tap(inRow('a', 'b1', cancel));
      await tester.pump();

      source.value = other;
      await tester.pump();
      a.rows.others['b9'] = b('b9', ImportPhase.done, settled: 3);
      a.lists.add(['b1', 'b9']);
      a.rows.changes.add(b('c1', ImportPhase.done, settled: 3));
      a.rows.hold!.complete();
      await tester.pump();

      expect(find.byType(ImportProgressRow), findsOneWidget);
      expect(find.byKey(rowKey('other', 'c1')), findsOneWidget);
      expect(find.textContaining('Preparing'), findsOneWidget);
      expect(find.textContaining('Done'), findsNothing);
      expect(other.rows.calls, isEmpty);
    });

    testWidgets('an account that has not been read yet shows no row of the '
        'one before, and a read error is not carried over', (tester) async {
      final a = make('a', {'b1': b('b1', ImportPhase.sending, settled: 1)});
      final fresh = ScriptedQueue('fresh', null);
      sources.add(fresh);
      await mount(tester, a);
      a.lists.addError(StateError('boom'));
      await tester.pump();
      expect(
        find.textContaining("Couldn't update your shared photos"),
        findsOneWidget,
      );

      source.value = fresh;
      await tester.pump();

      expect(find.byType(ImportProgressRow), findsNothing);
      expect(find.textContaining("Couldn't"), findsNothing);
      expect(find.text('Reading your shared photos'), findsOneWidget);
    });

    testWidgets('one account id under two bindings (another household) is '
        'two bindings: a batch id both use is a fresh row, with none of the '
        'first one\'s cancel, busy or failure state', (tester) async {
      final first = make('first', {
        'b1': b('b1', ImportPhase.sending, settled: 1),
      });
      final second = make('second', {
        'b1': b('b1', ImportPhase.sending),
      }, household: 'h2');
      expect(first.stamp.scope, second.stamp.scope, reason: 'one account');
      expect(first.stamp, isNot(second.stamp));
      first.rows.hold = Completer<void>();
      await mount(tester, first);
      await tester.tap(inRow('first', 'b1', cancel));
      await tester.pump();
      expect(find.textContaining('Cancelling'), findsOneWidget);

      source.value = second;
      await tester.pump();

      expect(find.textContaining('Cancelling'), findsNothing);
      expect(find.byKey(rowKey('first', 'b1')), findsNothing);
      expect(find.byKey(rowKey('second', 'b1')), findsOneWidget);
      expect(tester.widget<TextButton>(cancel).onPressed, isNotNull);
      expect(second.rows.calls, isEmpty);
      first.rows.hold!.complete();
      await tester.pump();
      expect(find.textContaining('Cancelling'), findsNothing);
    });

    testWidgets('a read that is still out when the binding changes is '
        'dropped, whether it ends well or not, and leaves nothing busy', (
      tester,
    ) async {
      for (final fails in [false, true]) {
        final first = make('first', {}, server: 'https://one.example');
        final second = make('second', {
          'b1': b('b1', ImportPhase.preparing),
        }, server: 'https://two.example');
        await mount(tester, first);
        first.lists.addError(StateError('boom'));
        await tester.pump();
        first.reloadHold = Completer<void>();
        await tester.tap(find.byKey(const ValueKey('import-queue-retry')));
        await tester.pump();
        expect(first.reloads, 1);

        source.value = second;
        await tester.pump();
        first.rows.others['zz'] = b('zz', ImportPhase.done, settled: 3);
        first
          ..reloadResult = ['zz']
          ..reloadFails = fails ? StateError('late boom') : null
          ..reloadHold!.complete();
        await tester.pump();

        expect(find.byType(ImportProgressRow), findsOneWidget);
        expect(find.byKey(rowKey('second', 'b1')), findsOneWidget);
        expect(find.textContaining("Couldn't"), findsNothing);
        expect(find.text('Trying again'), findsNothing);
        source.value = null;
        await tester.pump();
      }
    });

    testWidgets('a sign-out clears the rows; the next account sees only its '
        'own', (tester) async {
      final a = make('a', {'b1': b('b1', ImportPhase.sending, settled: 1)});
      final next = make('next', {});
      await mount(tester, a);
      expect(find.byType(ImportProgressRow), findsOneWidget);

      source.value = null;
      await tester.pump();
      expect(find.byType(ImportProgressRow), findsNothing);
      expect(find.text('No account is open'), findsOneWidget);
      a.lists.add(['b1']);
      a.rows.changes.add(b('b1', ImportPhase.sending, settled: 2));
      await tester.pump();
      expect(find.byType(ImportProgressRow), findsNothing);

      source.value = next;
      await tester.pump();
      expect(find.text('No imports'), findsOneWidget);
      expect(find.byType(ImportProgressRow), findsNothing);
    });
  });

  group('what a row can do from the screen', () {
    testWidgets('paused says why in fixed words and Resume is one request', (
      tester,
    ) async {
      final q = make('a', {
        'b1': b('b1', ImportPhase.paused, settled: 1, pausedFor: 'offline'),
        'b2': b('b2', ImportPhase.paused, pausedFor: 'waiting_for_wifi'),
        'b3': b('b3', ImportPhase.paused, pausedFor: 'access'),
      });
      q.rows.hold = Completer<void>();
      await mount(tester, q);

      expect(find.textContaining('Waiting for a connection.'), findsOne);
      expect(find.textContaining('Waiting for Wi-Fi.'), findsOne);
      expect(find.textContaining('Sign in again to continue.'), findsOne);
      await tester.tap(inRow('a', 'b1', resume));
      await tester.tap(inRow('a', 'b1', resume), warnIfMissed: false);
      await tester.pump();
      expect(q.rows.calls, ['resume']);
      q.rows.hold!.complete();
      await tester.pump();
    });

    testWidgets('finished batches say what was added and what was left out', (
      tester,
    ) async {
      final q = make('a', {
        'b1': b('b1', ImportPhase.done, total: 1, settled: 1, leftOut: 1),
        'b2': b('b2', ImportPhase.done, total: 5, settled: 5, leftOut: 2),
        'b3': b('b3', ImportPhase.cancelled, total: 5, settled: 2),
      });
      await mount(tester, q);

      expect(inRow('a', 'b1', find.textContaining('0 of 1 added')), findsOne);
      expect(inRow('a', 'b1', find.textContaining('1 left out')), findsOne);
      expect(inRow('a', 'b2', find.textContaining('3 of 5 added')), findsOne);
      expect(
        inRow('a', 'b3', find.textContaining('2 of 5 added before')),
        findsOne,
      );
      expect(find.textContaining('1 of 1'), findsNothing);
    });

    testWidgets('cancel is one request under taps at once; a thrown cancel '
        'says so and can be tried again', (tester) async {
      final q = make('a', {'b1': b('b1', ImportPhase.sending, settled: 1)});
      await mount(tester, q);

      q.rows
        ..fail = StateError('boom')
        ..hold = Completer<void>();
      await tester.tap(inRow('a', 'b1', cancel));
      await tester.tap(inRow('a', 'b1', cancel), warnIfMissed: false);
      await tester.pump();
      expect(q.rows.calls, ['cancel'], reason: 'one request in flight');
      q.rows.hold!.complete();
      await tester.pump();
      expect(tester.takeException(), isA<StateError>());
      expect(find.textContaining("Couldn't cancel"), findsOneWidget);

      q.rows
        ..fail = null
        ..hold = null;
      await tester.tap(inRow('a', 'b1', cancel));
      await tester.pump();
      expect(q.rows.calls, ['cancel', 'cancel']);
      expect(find.textContaining('Cancelling'), findsOneWidget);
    });

    testWidgets('cleanup is retried for its own batch only; a removal that '
        'failed stays pending', (tester) async {
      final q = make('a', {
        'b1': b('b1', ImportPhase.done, settled: 3),
        'b2': b('b2', ImportPhase.done, settled: 3),
      });
      q.rows.owedBatches.addAll(['b1', 'b2']);
      await mount(tester, q);

      await tester.tap(inRow('a', 'b1', retry));
      await tester.pump();
      expect(q.rows.calls, ['retry:b1']);
      expect(find.textContaining("Couldn't remove temporary"), findsOneWidget);
      expect(inRow('a', 'b2', retry), findsOneWidget);

      q.rows.retryClears = false;
      await tester.tap(inRow('a', 'b2', retry));
      await tester.pump();
      expect(q.rows.calls, ['retry:b1', 'retry:b2']);
      expect(find.textContaining("Couldn't remove temporary"), findsOneWidget);
    });
  });

  group('the screen is readable and reachable', () {
    testWidgets('the title is a heading and every button is a full target', (
      tester,
    ) async {
      final handle = tester.ensureSemantics();
      final q = make('a', {
        'b1': b('b1', ImportPhase.paused, settled: 1, pausedFor: 'offline'),
      });
      q.rows.owedBatches.add('b1');
      await mount(tester, q);

      expect(
        tester
            .getSemantics(find.text('Shared photos'))
            .getSemanticsData()
            .flagsCollection
            .isHeader,
        isTrue,
      );
      for (final f in [cancel, resume, retry]) {
        final size = tester.getSize(f);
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
        testWidgets('${theme.key}, ${dir.name}, text scale 2.0: rows, empty '
            'and no-account states fit', (tester) async {
          final q = make('a', {
            'b1': b('b1', ImportPhase.paused, settled: 1, pausedFor: 'offline'),
            'b2': b('b2', ImportPhase.done, total: 1, settled: 1, leftOut: 1),
          });
          q.rows.owedBatches.add('b2');
          await mount(tester, q, theme: theme.value, scale: 2, dir: dir);
          expect(tester.takeException(), isNull);
          expect(find.textContaining('Waiting for a connection.'), findsOne);
          expect(retry, findsOneWidget);

          source.value = make('empty', {});
          await tester.pump();
          expect(find.text('No imports'), findsOneWidget);
          source.value = null;
          await tester.pump();
          expect(find.text('No account is open'), findsOneWidget);
          expect(tester.takeException(), isNull);
        });
      }
    }
  });

  test('only the app root builds the screen, from the live token\'s household '
      'and with a read-only opener', () {
    final owners = <String>[];
    final binders = <String>[];
    for (final f in Directory('lib').listSync(recursive: true)) {
      if (f is! File || !f.path.endsWith('.dart')) continue;
      if (f.path.startsWith('lib/import/')) continue;
      final text = f.readAsStringSync();
      if (RegExp(r'\bImportQueueScreen\(').hasMatch(text)) owners.add(f.path);
      // A binding handed to the app: only the pass-through of a widget's own parameter.
      for (final m in RegExp(r'importStamp:\s*([^,)\n]+)').allMatches(text)) {
        if (m.group(1)!.trim() != 'widget.importStamp') binders.add(f.path);
      }
    }
    expect(owners, ['lib/app_root.dart']);
    expect(binders, isEmpty, reason: 'production binds from the token only');
    expect(
      File('lib/app_root.dart').readAsStringSync(),
      allOf(
        contains('session.tokens.household'),
        contains('session.tokens.serverConfirmedRevocation'),
      ),
    );
    final opener = File('lib/import/import_queue_file.dart').readAsStringSync();
    expect(opener, contains('OpenMode.readOnly'));
    expect(opener, isNot(contains('ImportQueue.open(')));
    expect(opener, isNot(contains('readWrite')));
  });
}
