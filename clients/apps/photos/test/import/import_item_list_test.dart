import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_item_words.dart';
import 'package:photos/import/import_progress_row.dart';
import 'package:stube_ui/stube_ui.dart';

import 'row_source_support.dart';

/// A scripted source that can also read the files of a share.
final class ItemsSource extends ScriptedSource implements ImportItemSource {
  ItemsSource(super.reading);

  List<ImportItemLine> lines = [];
  int reads = 0;
  Object? readFails;
  Completer<void>? readHold;

  @override
  Future<List<ImportItemLine>> items(String batchId) async {
    reads++;
    await readHold?.future;
    if (readFails != null) throw readFails!;
    return lines;
  }
}

ImportItemLine line(
  String id,
  int position,
  ImportItemReading reading, {
  String name = 'IMG_1.jpg',
  int total = 3,
}) => ImportItemLine(
  id: id,
  name: name,
  mediaType: 'image/jpeg',
  position: position,
  total: total,
  reading: reading,
);

const uploading = ImportItemReading('Uploading', detail: '40%', waits: true);
const added = ImportItemReading('Added', detail: 'In your library.');
const needs = ImportItemReading(
  'Needs you',
  detail: 'Sign in again to continue.',
  needsPerson: true,
);

Widget host(ImportRowSource source) => MaterialApp(
  theme: StubeTheme.light(),
  home: Scaffold(
    body: SingleChildScrollView(
      child: ImportProgressRow(source: source, batchId: 'b1'),
    ),
  ),
);

final showFiles = find.byKey(const ValueKey('import-files'));
final note = find.byKey(const ValueKey('import-items-note'));

void main() {
  testWidgets(
    'a_source_that_cannot_read_files_has_no_button_that_does_nothing',
    (tester) async {
      final source = ScriptedSource(at(ImportPhase.sending));
      addTearDown(source.close);
      await tester.pumpWidget(host(source));
      expect(showFiles, findsNothing);
    },
  );

  testWidgets(
    'show_files_lists_every_file_with_its_status_in_the_order_added',
    (tester) async {
      final source = ItemsSource(at(ImportPhase.sending))
        ..lines = [
          line('i1', 1, added, name: 'IMG_1.jpg'),
          line('i2', 2, uploading, name: 'IMG_2.jpg'),
          line('i3', 3, needs, name: 'IMG_3.jpg'),
        ];
      addTearDown(source.close);
      await tester.pumpWidget(host(source));
      expect(find.text('IMG_1.jpg'), findsNothing);
      await tester.tap(showFiles);
      await tester.pumpAndSettle();
      expect(find.text('Hide files'), findsOneWidget);
      expect(find.text('Added · In your library.'), findsOneWidget);
      expect(find.text('Uploading · 40%'), findsOneWidget);
      expect(
        find.text('Needs you · Sign in again to continue.'),
        findsOneWidget,
      );
      final y = [
        for (final n in ['IMG_1.jpg', 'IMG_2.jpg', 'IMG_3.jpg'])
          tester.getTopLeft(find.text(n)).dy,
      ];
      expect(y, orderedEquals([...y]..sort()));
      await tester.tap(showFiles);
      await tester.pumpAndSettle();
      expect(find.text('IMG_1.jpg'), findsNothing);
      expect(find.text('Show files'), findsOneWidget);
    },
  );

  testWidgets('a_file_without_a_name_is_its_place_in_the_share', (
    tester,
  ) async {
    final source = ItemsSource(at(ImportPhase.sending))
      ..lines = [line('i1', 2, added, name: ' ')];
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.tap(showFiles);
    await tester.pumpAndSettle();
    expect(find.text('Photo 2 of 3'), findsOneWidget);
  });

  testWidgets('one_note_says_it_continues_while_something_waits', (
    tester,
  ) async {
    final source = ItemsSource(at(ImportPhase.sending))
      ..lines = [line('i1', 1, uploading), line('i2', 2, uploading)];
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.tap(showFiles);
    await tester.pumpAndSettle();
    expect(note, findsOneWidget);
    expect(
      find.text('Continues by itself while Stube Photos is open.'),
      findsOneWidget,
    );
    source.lines = [line('i1', 1, added), line('i2', 2, needs)];
    source.changes.add(at(ImportPhase.paused, pausedFor: 'access'));
    await tester.pumpAndSettle();
    expect(note, findsNothing);
  });

  testWidgets('the_lines_follow_the_engine_and_a_burst_is_few_reads', (
    tester,
  ) async {
    final source = ItemsSource(at(ImportPhase.sending))
      ..lines = [line('i1', 1, uploading)];
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.tap(showFiles);
    await tester.pumpAndSettle();
    expect(find.text('Uploading · 40%'), findsOneWidget);
    final before = source.reads;
    source.lines = [line('i1', 1, added)];
    source.readHold = Completer<void>();
    for (var i = 0; i < 20; i++) {
      source.changes.add(
        at(ImportPhase.sending, bytesDone: i, bytesTotal: 100),
      );
    }
    // The events of another share are not this list's.
    source.changes.add(at(ImportPhase.sending, batch: 'b2'));
    await tester.pump();
    source.readHold!.complete();
    await tester.pumpAndSettle();
    expect(find.text('Added · In your library.'), findsOneWidget);
    expect(source.reads - before, lessThanOrEqualTo(2));
  });

  testWidgets('a_read_that_fails_says_so_keeps_the_lines_and_tries_again', (
    tester,
  ) async {
    final source = ItemsSource(at(ImportPhase.sending))
      ..lines = [line('i1', 1, added)];
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.tap(showFiles);
    await tester.pumpAndSettle();
    source.readFails = StateError('x');
    source.changes.add(at(ImportPhase.sending, settled: 1));
    await tester.pumpAndSettle();
    expect(find.text("Couldn't read the files."), findsOneWidget);
    expect(find.text('IMG_1.jpg'), findsOneWidget);
    source.readFails = null;
    await tester.tap(find.byKey(const ValueKey('import-items-retry')));
    await tester.pumpAndSettle();
    expect(find.text("Couldn't read the files."), findsNothing);
  });

  testWidgets('an_answer_that_arrives_after_the_list_is_closed_is_dropped', (
    tester,
  ) async {
    final source = ItemsSource(at(ImportPhase.sending))
      ..lines = [line('i1', 1, added)];
    addTearDown(source.close);
    source.readHold = Completer<void>();
    await tester.pumpWidget(host(source));
    await tester.tap(showFiles);
    await tester.pump();
    await tester.tap(showFiles);
    await tester.pump();
    source.readHold!.complete();
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(find.text('IMG_1.jpg'), findsNothing);
  });
}
