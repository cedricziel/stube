// The notice that automatic backup has not succeeded for a day.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/overdue_backup.dart';
import 'package:photos/backup/restore_attention.dart';
import 'package:photos/overdue_backup_notice.dart';
import 'package:photos/photos_backup_status.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  OverdueBackup? answer;
  var reads = 0;

  Future<OverdueBackup?> read() async {
    reads++;
    return answer;
  }

  setUp(() {
    answer = OverdueBackup(
      since: DateTime(2026, 3, 8, 12),
      stopReason: PhotosBackupHold.signInRequired.code,
    );
    reads = 0;
  });

  Future<void> show(
    WidgetTester tester, {
    VoidCallback? onOpen,
    Stream<Object?>? changes,
    Listenable? choice,
    Future<RestoreAttention?> Function()? restore,
  }) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: OverdueBackupNotice(
            read: read,
            onOpen: onOpen,
            changes: changes,
            choice: choice,
            restore: restore,
          ),
        ),
      ),
    );
    await tester.pump();
  }

  final words = find.textContaining('Automatic backup has not finished since');

  testWidgets('it says since when and why the last try stopped', (
    tester,
  ) async {
    await show(tester);

    expect(
      find.text(
        'Automatic backup has not finished since 8 Mar 2026. '
        'Last try: Sign in to continue backup.',
      ),
      findsOneWidget,
    );
    expect(find.text('Open Backup'), findsNothing);
  });

  testWidgets('no reason ends in two full stops', (tester) async {
    for (final hold in PhotosBackupHold.values) {
      answer = OverdueBackup(
        since: DateTime(2026, 3, 8),
        stopReason: hold.code,
      );
      await tester.pumpWidget(const SizedBox());
      await show(tester);
      expect(find.textContaining('Last try: '), findsOneWidget);
      expect(find.textContaining('..'), findsNothing);
    }
  });

  testWidgets('a reason without words is left out', (tester) async {
    answer = OverdueBackup(
      since: DateTime(2026, 3, 8),
      stopReason: 'cancelled',
    );
    await show(tester);

    expect(
      find.text('Automatic backup has not finished since 8 Mar 2026.'),
      findsOneWidget,
    );
  });

  testWidgets('what_a_restore_lost_and_an_overdue_backup_are_both_said', (
    tester,
  ) async {
    await show(
      tester,
      onOpen: () {},
      restore: () async => const RestoreAttention(gone: 3, heldUp: false),
    );

    expect(
      find.text(
        '3 items are gone from Stube since it was restored. Automatic '
        'backup has not finished since 8 Mar 2026. Last try: Sign in to '
        'continue backup.',
      ),
      findsOneWidget,
    );
    expect(find.text('Open Backup'), findsOneWidget);
  });

  testWidgets('a_held_up_check_is_said', (tester) async {
    answer = null;
    await show(
      tester,
      restore: () async => const RestoreAttention(gone: 1, heldUp: true),
    );

    expect(
      find.text(
        '1 item is gone from Stube since it was restored. A shared album '
        'is holding up the check of your photos.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('a_held_up_check_alone_says_why_it_checks', (tester) async {
    answer = null;
    await show(
      tester,
      restore: () async => const RestoreAttention(gone: 0, heldUp: true),
    );

    expect(
      find.text(
        'A shared album is holding up the check of your photos after '
        'Stube was restored.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('it takes no space when nothing is overdue', (tester) async {
    answer = null;
    await show(tester, onOpen: () {});

    expect(tester.getSize(find.byType(OverdueBackupNotice)).height, 0);
    expect(find.byType(TextButton), findsNothing);
  });

  testWidgets('it opens the Backup screen', (tester) async {
    var opened = 0;
    await show(tester, onOpen: () => opened++);

    await tester.tap(find.text('Open Backup'));
    expect(opened, 1);
  });

  testWidgets('a run that ended takes it away', (tester) async {
    final changes = StreamController<Object?>.broadcast(sync: true);
    addTearDown(changes.close);
    await show(tester, changes: changes.stream);
    expect(words, findsOneWidget);

    answer = null;
    changes.add(null);
    await tester.pumpAndSettle();
    expect(words, findsNothing);
  });

  testWidgets('turning automatic backup off takes it away', (tester) async {
    final on = ValueNotifier(true);
    addTearDown(on.dispose);
    await show(tester, choice: on);
    expect(words, findsOneWidget);

    answer = null;
    on.value = false;
    await tester.pumpAndSettle();
    expect(words, findsNothing);
  });

  testWidgets('it asks again when the app or its page comes back', (
    tester,
  ) async {
    await show(tester);
    expect(reads, 1);

    tester.binding
      ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
      ..handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pump();
    expect(reads, 2);

    final navigator = tester.state<NavigatorState>(find.byType(Navigator));
    unawaited(
      navigator.push(
        MaterialPageRoute<void>(builder: (_) => const SizedBox.expand()),
      ),
    );
    await tester.pumpAndSettle();
    answer = null;
    navigator.pop();
    await tester.pumpAndSettle();
    expect(reads, 3);
    expect(words, findsNothing);
  });

  testWidgets('it fits a phone with large text', (tester) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await show(tester, onOpen: () {});

    expect(tester.takeException(), isNull);
    expect(words, findsOneWidget);
  });

  testWidgets('the library shows it in the language of its own page', (
    tester,
  ) async {
    Widget page({required bool translated}) {
      final notice = OverdueBackupNotice(
        key: UniqueKey(),
        read: read,
        onOpen: () {},
      );
      return MaterialApp(
        theme: StubeTheme.light(),
        home: StubeLanguageScope(
          language: StubeLanguage.german,
          child: Scaffold(
            body: translated ? StubeTranslated(child: notice) : notice,
          ),
        ),
      );
    }

    await tester.pumpWidget(page(translated: false));
    await tester.pumpAndSettle();
    expect(words, findsOneWidget);
    expect(find.text('Open Backup'), findsOneWidget);

    await tester.pumpWidget(page(translated: true));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('Die automatische Sicherung ist seit dem'),
      findsOneWidget,
    );
    expect(find.text('Sicherung öffnen'), findsOneWidget);
  });
}
