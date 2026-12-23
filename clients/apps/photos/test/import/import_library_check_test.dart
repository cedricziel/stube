// What the row of a finished share offers for the library check (design A28): one button, only
// when the share is done and its source can check; what came of it is said in words, and a look
// that failed is never worded as a file that was not found.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_library_check.dart';
import 'package:photos/import/import_progress_row.dart';
import 'package:stube_ui/stube_ui.dart';

import 'row_source_support.dart';

final class CheckingSource extends ScriptedSource
    implements ImportLibrarySource {
  CheckingSource(super.reading);

  LibraryCheck answer = const LibraryCheck(
    LibraryCheckOutcome.checked,
    found: 3,
  );
  bool fails = false;
  bool allowed = true;
  Completer<void>? gate;

  @override
  bool canCheckLibrary(String batchId) => allowed;

  @override
  Future<LibraryCheck> checkLibrary(String batchId) async {
    calls.add('checkLibrary');
    if (fails) throw StateError('no');
    await gate?.future;
    return answer;
  }
}

Widget host(ImportRowSource source) => MaterialApp(
  theme: StubeTheme.light(),
  home: Scaffold(
    body: SingleChildScrollView(
      child: ImportProgressRow(source: source, batchId: 'b1'),
    ),
  ),
);

final check = find.byKey(const ValueKey('import-library-check'));

Future<void> open(WidgetTester tester, ImportRowSource source) async {
  await tester.pumpWidget(host(source));
  await tester.pump();
}

void main() {
  testWidgets('a_finished_share_offers_the_check', (tester) async {
    final source = CheckingSource(at(ImportPhase.done, settled: 3));
    addTearDown(source.close);
    await open(tester, source);

    expect(check, findsOneWidget);
    expect(find.text('Check in the library'), findsOneWidget);
  });

  for (final phase in [
    ImportPhase.queued,
    ImportPhase.planning,
    ImportPhase.sending,
    ImportPhase.paused,
    ImportPhase.cancelled,
  ]) {
    testWidgets('a_share_that_is_${phase.name}_has_no_check', (tester) async {
      final source = CheckingSource(at(phase));
      addTearDown(source.close);
      await open(tester, source);

      expect(check, findsNothing);
    });
  }

  testWidgets('a_source_that_cannot_check_shows_no_button', (tester) async {
    final plain = ScriptedSource(at(ImportPhase.done, settled: 3));
    addTearDown(plain.close);
    await open(tester, plain);
    expect(check, findsNothing);

    final refusing = CheckingSource(at(ImportPhase.done, settled: 3))
      ..allowed = false;
    addTearDown(refusing.close);
    await open(tester, refusing);
    expect(check, findsNothing);
  });

  Future<void> tapCheck(WidgetTester tester) async {
    await tester.tap(check);
    await tester.pump();
    await tester.pump();
  }

  final words = <String, (LibraryCheck, List<String>, List<String>)>{
    'all_found': (
      const LibraryCheck(LibraryCheckOutcome.checked, found: 3),
      ['All 3 files are in your library.'],
      ['not found'],
    ),
    'some_not_found': (
      const LibraryCheck(LibraryCheckOutcome.checked, found: 2, notFound: 1),
      ['1 file not found', 'processing', 'hidden', 'trash'],
      ['gone', 'lost'],
    ),
    'refused': (
      const LibraryCheck(LibraryCheckOutcome.denied),
      ["can't look"],
      ['not found'],
    ),
    'rate_limited': (
      const LibraryCheck(LibraryCheckOutcome.rateLimited),
      ['busy'],
      ['not found'],
    ),
    'no_answer': (
      const LibraryCheck(LibraryCheckOutcome.couldNotCheck),
      ["Couldn't check", 'not mean'],
      ['are not found'],
    ),
    'not_now': (
      const LibraryCheck(LibraryCheckOutcome.notNow),
      ["isn't finished"],
      ['not found'],
    ),
    'nothing': (
      const LibraryCheck(LibraryCheckOutcome.nothing),
      ['nothing to look up'],
      ['not found'],
    ),
  };
  for (final MapEntry(key: name, value: (answer, say, never))
      in words.entries) {
    testWidgets('the_check_says_$name', (tester) async {
      final source = CheckingSource(at(ImportPhase.done, settled: 3))
        ..answer = answer;
      addTearDown(source.close);
      await open(tester, source);

      await tapCheck(tester);

      expect(source.calls, ['checkLibrary']);
      final shown = tester
          .widget<Text>(
            find.descendant(
              of: find.byKey(const ValueKey('import-library-note')),
              matching: find.byType(Text),
            ),
          )
          .data!;
      for (final part in say) {
        expect(shown, contains(part));
      }
      for (final part in never) {
        expect(shown, isNot(contains(part)));
      }
    });
  }

  testWidgets('a_check_that_throws_says_it_could_not_check', (tester) async {
    final source = CheckingSource(at(ImportPhase.done, settled: 3))
      ..fails = true;
    addTearDown(source.close);
    await open(tester, source);

    await tapCheck(tester);
    expect(tester.takeException(), isA<StateError>());

    expect(find.textContaining("Couldn't check"), findsOneWidget);
    expect(find.textContaining('not found'), findsNothing);
  });

  testWidgets('the_button_waits_while_the_server_is_asked', (tester) async {
    final gate = Completer<void>();
    final source = CheckingSource(at(ImportPhase.done, settled: 3))
      ..gate = gate;
    addTearDown(source.close);
    await open(tester, source);

    await tapCheck(tester);
    expect(tester.widget<TextButton>(check).onPressed, isNull);
    await tester.tap(check, warnIfMissed: false);
    gate.complete();
    await tester.pump();
    await tester.pump();

    expect(source.calls, ['checkLibrary'], reason: 'one look, not two');
    expect(tester.widget<TextButton>(check).onPressed, isNotNull);
  });
}
