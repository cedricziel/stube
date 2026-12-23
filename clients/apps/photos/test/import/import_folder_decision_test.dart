// What the row of a share held because its landing folder is shared offers (design A26): Import
// anyway (only when the whole audience was read) and a new private folder, each after a dialog
// and each reaching the engine once.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_folder_decision.dart';
import 'package:photos/import/import_progress_row.dart';
import 'package:stube_ui/stube_ui.dart';

import 'row_source_support.dart';

final class FolderSource extends ScriptedSource implements ImportFolderSource {
  FolderSource(super.reading);

  FolderHold? folder = const FolderHold(
    importAnyway: true,
    seen: 'audience-1',
    name: 'Shared to Stube',
  );
  FolderAnswer answer = FolderAnswer.done;
  bool fails = false;

  /// What the row gave as the audience it showed.
  String? shown;

  /// Holds the engine's answer to a decision until it completes.
  Completer<void>? gate;

  /// A decision that finds the folder unreadable turns the hold into another reason: no folder
  /// decision is offered after it.
  bool holdGoesAway = false;

  Future<FolderAnswer> _decided(String call) async {
    calls.add(call);
    if (fails) throw StateError('no');
    await gate?.future;
    if (holdGoesAway) folder = null;
    return answer;
  }

  @override
  Future<FolderHold?> folderHold(String batchId) async => folder;

  @override
  Future<FolderAnswer> importAnyway(String batchId, String shown) {
    this.shown = shown;
    return _decided('importAnyway');
  }

  @override
  Future<FolderAnswer> chooseNewFolder(String batchId) =>
      _decided('chooseNewFolder');
}

Widget host(ImportRowSource source) => MaterialApp(
  theme: StubeTheme.light(),
  home: Scaffold(
    body: SingleChildScrollView(
      child: ImportProgressRow(source: source, batchId: 'b1'),
    ),
  ),
);

Finder inDialog(String label) => find.descendant(
  of: find.byType(AlertDialog),
  matching: find.widgetWithText(TextButton, label),
);

final importAnyway = find.byKey(const ValueKey('import-folder-import-anyway'));
final newFolder = find.byKey(const ValueKey('import-folder-new'));

FolderSource held({FolderHold? hold}) {
  final source = FolderSource(
    at(ImportPhase.paused, pausedFor: 'folder_shared'),
  );
  if (hold != null) source.folder = hold;
  return source;
}

void main() {
  testWidgets('a_source_without_folder_decisions_has_no_folder_buttons', (
    tester,
  ) async {
    final source = ScriptedSource(
      at(ImportPhase.paused, pausedFor: 'folder_shared'),
    );
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    expect([importAnyway, newFolder].map(tester.any), everyElement(isFalse));
  });

  testWidgets('a_shared_folder_offers_import_anyway_and_a_new_folder', (
    tester,
  ) async {
    final source = held();
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    expect([importAnyway, newFolder].map(tester.any), everyElement(isTrue));
  });

  testWidgets('a_folder_whose_audience_was_not_read_offers_only_a_new_folder', (
    tester,
  ) async {
    final source = held(
      hold: const FolderHold(importAnyway: false, name: 'Shared to Stube'),
    );
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    expect(importAnyway, findsNothing);
    expect(newFolder, findsOneWidget);
  });

  testWidgets('a_share_that_is_not_paused_has_no_folder_buttons', (
    tester,
  ) async {
    final source = FolderSource(at(ImportPhase.sending));
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    expect([importAnyway, newFolder].map(tester.any), everyElement(isFalse));
  });

  testWidgets('import_anyway_asks_first_and_says_who_can_see_the_photos', (
    tester,
  ) async {
    final source = held();
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(importAnyway);
    await tester.pumpAndSettle();
    expect(find.textContaining('visible to other people'), findsOneWidget);
    await tester.tap(inDialog('Cancel'));
    await tester.pumpAndSettle();
    expect(source.calls, isEmpty);

    await tester.tap(importAnyway);
    await tester.pumpAndSettle();
    await tester.tap(inDialog('Import anyway'));
    await tester.pumpAndSettle();

    expect(source.calls, ['importAnyway']);
  });

  testWidgets('a_refused_import_anyway_says_the_folder_changed', (
    tester,
  ) async {
    final source = held()..answer = FolderAnswer.changed;
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(importAnyway);
    await tester.pumpAndSettle();
    await tester.tap(inDialog('Import anyway'));
    await tester.pumpAndSettle();

    expect(
      find.textContaining('Who can see the folder changed'),
      findsOneWidget,
    );
    expect(importAnyway, findsOneWidget);
  });

  testWidgets('a_new_private_folder_asks_first_and_leaves_the_shared_one', (
    tester,
  ) async {
    final source = held();
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(newFolder);
    await tester.pumpAndSettle();
    expect(find.textContaining('stay as they are'), findsOneWidget);
    await tester.tap(inDialog('Use a new folder'));
    await tester.pumpAndSettle();

    expect(source.calls, ['chooseNewFolder']);
  });

  Future<void> tapNewFolder(WidgetTester tester) async {
    await tester.tap(newFolder);
    await tester.pumpAndSettle();
    await tester.tap(inDialog('Use a new folder'));
    await tester.pumpAndSettle();
  }

  Future<void> tapImportAnyway(WidgetTester tester) async {
    await tester.tap(importAnyway);
    await tester.pumpAndSettle();
    await tester.tap(inDialog('Import anyway'));
    await tester.pumpAndSettle();
  }

  testWidgets(
    'a_folder_that_cannot_be_checked_says_so_after_the_hold_is_gone',
    (tester) async {
      final source = held()
        ..answer = FolderAnswer.couldNotCheck
        ..holdGoesAway = true;
      addTearDown(source.close);
      await tester.pumpWidget(host(source));
      await tester.pump();

      await tapImportAnyway(tester);

      expect(
        find.textContaining("Couldn't check the folder"),
        findsOneWidget,
        reason: 'the buttons went with the hold, the words must not',
      );
      expect(importAnyway, findsNothing);
    },
  );

  testWidgets('a_new_folder_that_cannot_be_checked_says_so', (tester) async {
    final source = held()
      ..answer = FolderAnswer.couldNotCheck
      ..holdGoesAway = true;
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tapNewFolder(tester);

    expect(find.textContaining("Couldn't check the folder"), findsOneWidget);
  });

  testWidgets('a_new_folder_under_a_shared_folder_says_why_none_was_made', (
    tester,
  ) async {
    final source = held()..answer = FolderAnswer.parentShared;
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tapNewFolder(tester);

    expect(find.textContaining('A folder above it is shared'), findsOneWidget);
    expect(find.textContaining("Couldn't set up"), findsNothing);
  });

  testWidgets('a_decision_for_a_share_that_is_not_waiting_says_so', (
    tester,
  ) async {
    final source = held()..answer = FolderAnswer.notNow;
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tapNewFolder(tester);

    expect(
      find.text('This share is not waiting for a decision any more.'),
      findsOneWidget,
    );
  });

  testWidgets('import_anyway_gives_the_engine_the_audience_it_showed', (
    tester,
  ) async {
    final source = held();
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tapImportAnyway(tester);

    expect(source.shown, 'audience-1');
  });

  testWidgets('both_dialogs_name_the_folder', (tester) async {
    final source = held();
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(importAnyway);
    await tester.pumpAndSettle();
    expect(
      find.descendant(
        of: find.byType(AlertDialog),
        matching: find.textContaining('Shared to Stube'),
      ),
      findsWidgets,
    );
    await tester.tap(inDialog('Cancel'));
    await tester.pumpAndSettle();

    await tester.tap(newFolder);
    await tester.pumpAndSettle();
    expect(
      find.descendant(
        of: find.byType(AlertDialog),
        matching: find.textContaining('Shared to Stube'),
      ),
      findsWidgets,
    );
  });

  testWidgets('a_failed_decision_says_so_and_can_be_tried_again', (
    tester,
  ) async {
    final source = held()..fails = true;
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(newFolder);
    await tester.pumpAndSettle();
    await tester.tap(inDialog('Use a new folder'));
    await tester.pumpAndSettle();
    tester.takeException();

    expect(find.text("Couldn't do that. Try again."), findsOneWidget);
    expect(tester.widget<TextButton>(newFolder).onPressed, isNotNull);
  });

  testWidgets('a_folder_decision_shows_it_is_working_and_cancel_waits', (
    tester,
  ) async {
    final source = held()..gate = Completer<void>();
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(importAnyway);
    await tester.pumpAndSettle();
    await tester.tap(inDialog('Import anyway'));
    await tester.pump();

    expect(find.byType(StubeLoading), findsOneWidget);
    expect(
      tester
          .widget<TextButton>(find.byKey(const ValueKey('import-cancel')))
          .onPressed,
      isNull,
    );

    source.gate!.complete();
    await tester.pumpAndSettle();
    expect(find.byType(StubeLoading), findsNothing);
  });

  testWidgets(
    'what_a_refused_folder_decision_says_stays_when_the_share_went_on',
    (tester) async {
      final source = held()..answer = FolderAnswer.notNow;
      addTearDown(source.close);
      await tester.pumpWidget(host(source));
      await tester.pump();

      await tester.tap(newFolder);
      await tester.pumpAndSettle();
      // The share went on while the person was asked.
      source
        ..folder = null
        ..reading = at(ImportPhase.sending);
      source.changes.add(source.reading!);
      await tester.pump();
      await tester.tap(inDialog('Use a new folder'));
      await tester.pumpAndSettle();

      expect(find.byKey(const ValueKey('import-folder-new')), findsNothing);
      expect(
        find.text('This share is not waiting for a decision any more.'),
        findsOneWidget,
      );
    },
  );
}
