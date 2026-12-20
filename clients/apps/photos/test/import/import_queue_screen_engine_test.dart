// The queue screen over two real accounts: each with its own queue file, staging,
// engine and fake server. Switching accounts shows only the other account's
// batches, a late change of the first one is dropped, and a sign-out clears the
// screen. Gates are made in the real zone (the lesson of the progress row's hang).

import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_progress_row.dart';
import 'package:photos/import/import_queue_screen.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_intake.dart' show NativeShare;
import 'package:stube_ui/stube_ui.dart';

import 'foreground_support.dart';
import 'share_intake_support.dart';

const grace = AccountScope(server: 'https://home.example', account: 'grace');
const graceHome = EligibleAccount(scope: grace, household: 'h1');

/// The real queue and engine of one account, as the screen reads them.
final class EngineQueue implements ImportQueueSource {
  EngineQueue(this.h);

  final Harness h;
  final lists = StreamController<List<String>>.broadcast(sync: true);
  @override
  List<String>? batches;

  @override
  late final ImportSessionStamp stamp = ImportSessionStamp(
    scope: h.rig.queue.scope,
    household: 'h1',
    tokenGeneration: 1,
    aclEpoch: 1,
  );
  @override
  late final ImportRowSource rows = ImportRowSource.of(h.engine);
  @override
  Stream<List<String>> get changes => lists.stream;

  @override
  Future<List<String>> reload() async =>
      batches = [for (final b in await h.rig.queue.batches()) b.id];

  /// Reads the account's own batches from its queue and says so.
  Future<void> refresh() async => lists.add(await reload());
}

void main() {
  testWidgets('two real accounts: the screen shows one at a time, drops the '
      'first one\'s late change and clears on sign-out', (tester) async {
    final dir = Directory.systemTemp.createTempSync('stube-queue-screen-');
    Future<T> io<T>(Future<T> Function() body) async =>
        (await tester.runAsync(body)) as T;
    Future<void> frames([int n = 6]) async {
      for (var i = 0; i < n; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 10)),
        );
        await tester.pump(const Duration(milliseconds: 50));
      }
    }

    final a = await io(
      () => Harness.open(executor: NativeDatabase(File('${dir.path}/a.db'))),
    );
    final g = await io(
      () => Harness.open(
        scope: grace,
        executor: NativeDatabase(File('${dir.path}/g.db')),
      ),
    );
    final qa = EngineQueue(a);
    final qg = EngineQueue(g);
    final shown = ValueNotifier<ImportQueueSource?>(qa);
    Future<void> Function()? release;
    try {
      for (final h in [a, g]) {
        h.bridge.items = 1;
        h.bridge.declared[0] = 40;
        h.bridge.active = NativeShare(shareId: 1, itemCount: 1);
      }
      final go = await io(
        () async => a.server.hold((s) => s.method == 'PATCH'),
      );
      var released = false;
      release = () => io(() async {
        if (released) return;
        released = true;
        go();
      });
      await io(() async => a.engine.submit(await a.stage()));
      await io(() => a.server.held!.future);
      g.reader.answer = view(accounts: const [graceHome]);
      await io(() async => g.engine.submit(await g.stage(account: graceHome)));
      await io(() => g.engine.whenIdle());
      await io(qa.refresh);
      await io(qg.refresh);

      tester.view
        ..physicalSize = const Size(420, 1000)
        ..devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: ValueListenableBuilder<ImportQueueSource?>(
            valueListenable: shown,
            builder: (_, value, _) => ImportQueueScreen(source: value),
          ),
        ),
      );
      await frames(2);
      expect(find.textContaining('Uploading'), findsOneWidget);
      expect(find.text('Cancel'), findsOneWidget);

      shown.value = qg;
      await frames(2);
      expect(find.byType(ImportProgressRow), findsOneWidget);
      expect(find.textContaining('Done'), findsOneWidget);
      expect(find.textContaining('1 of 1 added'), findsOneWidget);
      expect(find.textContaining('Uploading'), findsNothing);
      expect(find.text('Cancel'), findsNothing);

      await release();
      await io(() => a.engine.whenIdle());
      await io(qa.refresh);
      await frames(2);
      expect(find.textContaining('Uploading'), findsNothing);
      expect(find.byType(ImportProgressRow), findsOneWidget);

      shown.value = qa;
      await frames(2);
      expect(find.byType(ImportProgressRow), findsOneWidget);
      expect(find.textContaining('Done'), findsOneWidget);

      shown.value = null;
      await frames(2);
      expect(find.byType(ImportProgressRow), findsNothing);
      expect(find.text('No account is open'), findsOneWidget);
    } finally {
      await release?.call();
      await tester.pumpWidget(const SizedBox());
      await tester.runAsync(() async {
        await a.engine.whenIdle();
        await g.engine.whenIdle();
        await qa.lists.close();
        await qg.lists.close();
        await a.dispose();
        await g.dispose();
      });
      dir.deleteSync(recursive: true);
    }
  });
}
