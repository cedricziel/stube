// The one row for the shares that run (photos-share-import 4.13): what it says for every mix of
// states, that it follows only the engine's own progress stream, and what a tap does.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_progress_row.dart' show ImportRowWords;
import 'package:photos/import/import_tray.dart';
import 'package:stube_ui/stube_ui.dart';

ImportProgress _p(
  String id,
  ImportPhase phase, {
  int total = 4,
  int settled = 0,
  int leftOut = 0,
  int bytesDone = 0,
  int bytesTotal = 0,
  String? pausedFor,
  bool? byItself,
}) => ImportProgress(
  batchId: id,
  phase: phase,
  total: total,
  settled: settled,
  leftOut: leftOut,
  bytesDone: bytesDone,
  bytesTotal: bytesTotal,
  pausedFor: pausedFor,
  goesOnByItself: byItself ?? false,
);

ImportTrayReading? _read(
  List<ImportProgress> all, {
  Set<String> owed = const {},
}) => ImportTrayReading.of(all, cleanupOwed: owed.contains);

void main() {
  group('the reading', () {
    test('nothing_open_says_nothing', () {
      expect(_read([]), isNull);
      expect(
        _read([
          _p('a', ImportPhase.done, settled: 4),
          _p('b', ImportPhase.cancelled, settled: 1),
        ]),
        isNull,
      );
    });

    test('one_share_that_runs_says_what_was_added_of_what_it_holds', () {
      final r = _read([_p('a', ImportPhase.sending, settled: 1, leftOut: 1)])!;

      expect(r.kind, ImportTrayKind.running);
      expect(r.label, 'Uploading');
      expect(r.detail, '0 of 4 added · 1 left out');
    });

    test('several_shares_that_run_are_one_row_with_summed_counts', () {
      final r = _read([
        _p('a', ImportPhase.sending, total: 4, settled: 2),
        _p('b', ImportPhase.queued, total: 6),
        _p('c', ImportPhase.done, total: 9, settled: 9),
      ])!;

      expect(r.label, 'Uploading 2 shares');
      expect(r.detail, '2 of 10 added', reason: 'a share that is over is out');
    });

    test('every_phase_before_done_counts_as_running', () {
      for (final phase in [
        ImportPhase.queued,
        ImportPhase.preparing,
        ImportPhase.planning,
        ImportPhase.sending,
      ]) {
        expect(_read([_p('a', phase)])!.kind, ImportTrayKind.running);
      }
    });

    test('a_pause_that_ends_by_itself_says_paused_and_why', () {
      for (final reason in [
        'offline',
        'waiting_for_wifi',
        'roaming',
        'unavailable',
        'waiting_asset',
        'adding_to_album',
        'network',
        'timed_out',
        'server_busy',
        'folder_unknown',
      ]) {
        final r = _read([
          _p('a', ImportPhase.paused, pausedFor: reason, byItself: true),
        ])!;
        expect(r.kind, ImportTrayKind.waiting, reason: reason);
        expect(r.label, 'Paused');
        expect(r.detail, ImportRowWords.pause(reason));
        expect(
          r.detail,
          isNot(contains('Shared photos')),
          reason: 'nothing to do',
        );
      }
    });

    test('the_engines_word_decides_not_the_name_of_the_reason', () {
      final waits = _read([
        _p(
          'a',
          ImportPhase.paused,
          pausedFor: 'a_reason_nobody_listed',
          byItself: true,
        ),
      ])!;
      expect(waits.kind, ImportTrayKind.waiting);
      expect(waits.detail, isNot(contains('Resume')));

      final needs = _read([_p('a', ImportPhase.paused, pausedFor: 'offline')])!;
      expect(
        needs.kind,
        ImportTrayKind.needsPerson,
        reason: 'the engine did not say it goes on',
      );
    });

    test('a_pause_the_person_must_end_says_so_and_names_the_next_step', () {
      for (final reason in ['access', 'auth_retry', 'account_mismatch']) {
        final r = _read([_p('a', ImportPhase.paused, pausedFor: reason)])!;
        expect(r.kind, ImportTrayKind.needsPerson, reason: reason);
        expect(r.label, 'A share needs you');
        expect(
          r.detail,
          '${ImportRowWords.pause(reason)} Tap to open Shared photos.',
        );
      }
    });

    test('a_share_that_needs_the_person_comes_before_one_that_runs', () {
      final r = _read([
        _p('a', ImportPhase.sending, settled: 1),
        _p('b', ImportPhase.paused, pausedFor: 'access'),
        _p('c', ImportPhase.paused, pausedFor: 'offline', byItself: true),
        _p('d', ImportPhase.paused, pausedFor: 'unreadable'),
      ])!;

      expect(r.kind, ImportTrayKind.needsPerson);
      expect(r.label, '2 shares need you');
      expect(r.reason, 'access', reason: 'the first of them says why');
    });

    test('a_share_that_runs_comes_before_one_that_waits', () {
      final r = _read([
        _p('a', ImportPhase.paused, pausedFor: 'offline', byItself: true),
        _p('b', ImportPhase.sending),
      ])!;

      expect(r.kind, ImportTrayKind.running);
      expect(r.label, 'Uploading');
    });

    test('copies_that_could_not_be_removed_stay_in_the_row_after_the_share_is_over', () {
      final r = _read([_p('a', ImportPhase.done, settled: 4)], owed: {'a'})!;

      expect(r.kind, ImportTrayKind.needsPerson);
      expect(
        r.detail,
        "Couldn't remove temporary copies. Tap to open Shared photos.",
      );
    });

    test('the_bytes_of_every_open_share_are_summed', () {
      final r = _read([
        _p('a', ImportPhase.sending, bytesDone: 10, bytesTotal: 40),
        _p(
          'b',
          ImportPhase.paused,
          pausedFor: 'offline',
          byItself: true,
          bytesDone: 5,
          bytesTotal: 20,
        ),
      ])!;

      expect((r.bytesDone, r.bytesTotal), (15, 60));
    });
  });

  group('the model', () {
    late StreamController<ImportProgress> events;
    late List<ImportProgress> now;
    late Set<String> owed;
    late ImportTrayModel model;

    setUp(() {
      events = StreamController<ImportProgress>.broadcast(sync: true);
      now = [];
      owed = {};
      model = ImportTrayModel(
        progress: events.stream,
        readings: () => now,
        cleanupOwed: owed.contains,
      );
    });
    tearDown(() async {
      model.dispose();
      await events.close();
    });

    test(
      'it_starts_from_what_the_engine_holds_and_follows_the_stream',
      () async {
        model.dispose();
        now = [_p('a', ImportPhase.sending, settled: 1)];
        model = ImportTrayModel(
          progress: events.stream,
          readings: () => now,
          cleanupOwed: owed.contains,
        );
        expect(model.reading!.detail, '1 of 4 added');

        var told = 0;
        model.addListener(() => told++);
        events.add(_p('a', ImportPhase.sending, settled: 3));

        expect(model.reading!.detail, '3 of 4 added');
        expect(told, 1);
      },
    );

    test('it_goes_when_every_share_is_done_and_comes_back_with_the_next', () {
      expect(model.reading, isNull);
      events.add(_p('a', ImportPhase.sending));
      expect(model.reading, isNotNull);
      events.add(_p('a', ImportPhase.done, settled: 4));
      expect(model.reading, isNull);
      events.add(_p('b', ImportPhase.queued));
      expect(model.reading!.label, 'Uploading');
    });

    test('a_later_reading_of_a_share_replaces_the_earlier_one', () {
      events.add(
        _p('a', ImportPhase.paused, pausedFor: 'offline', byItself: true),
      );
      expect(model.reading!.label, 'Paused');
      events.add(_p('a', ImportPhase.sending));
      expect(model.reading!.label, 'Uploading');
    });

    test('after_dispose_a_reading_changes_nothing', () {
      var told = 0;
      model.addListener(() => told++);
      model.dispose();
      events.add(_p('a', ImportPhase.sending));
      expect(told, 0);
    });
  });

  group('the row', () {
    late StreamController<ImportProgress> events;
    late ImportTrayModel model;
    var opened = 0;

    Future<void> show(WidgetTester tester, List<ImportProgress> seed) async {
      events = StreamController<ImportProgress>.broadcast(sync: true);
      model = ImportTrayModel(
        progress: events.stream,
        readings: () => seed,
        cleanupOwed: (_) => false,
      );
      opened = 0;
      addTearDown(() async {
        model.dispose();
        await events.close();
      });
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: Scaffold(
            body: Align(
              alignment: Alignment.bottomCenter,
              child: ImportTrayRow(model: model, onOpen: () => opened++),
            ),
          ),
        ),
      );
    }

    testWidgets('nothing_is_drawn_while_nothing_is_open', (tester) async {
      await show(tester, []);

      expect(find.byType(StubeProgressRow), findsNothing);
    });

    testWidgets('the_row_shows_the_bar_from_bytes_and_a_tap_opens_imports', (
      tester,
    ) async {
      await show(tester, [
        _p('a', ImportPhase.sending, bytesDone: 10, bytesTotal: 40),
      ]);

      final row = tester.widget<StubeProgressRow>(
        find.byType(StubeProgressRow),
      );
      expect((row.label, row.done, row.total), ('Uploading', 10, 40));
      expect(row.detail, '0 of 4 added');
      expect(
        find.bySemanticsLabel(RegExp('Uploading')),
        findsWidgets,
        reason: 'a screen reader reads it',
      );

      await tester.tap(find.byKey(const ValueKey('import-tray-row')));
      expect(opened, 1);
    });

    testWidgets('without_sizes_the_bar_follows_the_files', (tester) async {
      await show(tester, [_p('a', ImportPhase.sending, settled: 1)]);

      final row = tester.widget<StubeProgressRow>(
        find.byType(StubeProgressRow),
      );
      expect((row.done, row.total), (1, 4));
    });

    testWidgets('it_follows_the_stream_and_goes_when_the_share_is_done', (
      tester,
    ) async {
      await show(tester, [_p('a', ImportPhase.sending)]);

      events.add(
        _p('a', ImportPhase.paused, pausedFor: 'offline', byItself: true),
      );
      await tester.pump();
      expect(find.text('Paused'), findsOneWidget);
      expect(find.text('Waiting for a connection.'), findsOneWidget);

      events.add(_p('a', ImportPhase.done, settled: 4));
      await tester.pump();
      expect(find.byType(StubeProgressRow), findsNothing);
    });
  });
}
