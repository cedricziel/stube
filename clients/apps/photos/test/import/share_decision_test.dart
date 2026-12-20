// The confirmation sheet's decisions reach the foreground import for ONE staged
// share (task 4.3e): bound to that share when the controller is made, exactly one
// terminal action, only its own unconfirmed staging deleted, failures shown in
// words and retried without losing a confirmed share. Real sheet, real staging,
// real queue (a file database), real gate and engine; only the transports are
// fake.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/destination_rules.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/share_decision.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_intake.dart' show NativeShare;
import 'package:photos/import/share_sheet.dart';
import 'package:photos/import/staging_adoption.dart';
import 'package:stube_ui/stube_ui.dart';

import 'foreground_support.dart';
import 'share_intake_support.dart';
import 'support.dart';

const album = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4a1';
const notGlobal = 'a-trip';

const _ada = ShareAccount(
  identity: ShareIdentity(scope: ada, household: 'h1'),
  label: 'Ada',
  serverName: 'home.example',
  householdName: 'Home',
);
const _grace = ShareAccount(
  identity: ShareIdentity(scope: grace, household: 'h1'),
  label: 'Grace',
  serverName: 'home.example',
  householdName: 'Home',
);

final add = find.byKey(const ValueKey('share-confirm'));
final cancel = find.byKey(const ValueKey('share-dismiss'));
final ackBox = find.byKey(const ValueKey('share-ack'));
final cellularSwitch = find.byKey(const ValueKey('share-cellular'));
final privateTile = find.byKey(const ValueKey('share-private'));
Finder albumTile(String id) => find.byKey(ValueKey('share-album-$id'));
final errors = find.byWidgetPredicate(
  (w) => w is StubeMessageBlock && w.isError,
);

/// One staged share, its controller and the sheet on screen.
final class Env {
  Env(this.tester, this.dir, this.file);

  final WidgetTester tester;
  final Directory dir;
  final File file;
  late Harness h;
  late StagedShare share;
  late ShareDecision decision;
  final navigator = GlobalKey<NavigatorState>();
  final List<String> steps = [];
  final Map<String, Completer<void>> holds = {};
  final Set<String> fails = {};
  final List<Harness> boots = [];
  List<ShareAccount> accounts = const [_ada];
  bool networkAllowed = true;
  DateTime Function()? sheetNow;
  int baseline = 0;

  /// The album service's calls but the own-albums list the sheet reads.
  List<String> get albumWrites => [
    for (final call in h.rig.albums.calls)
      if (call != 'list') call,
  ];

  /// How often the gate asked what the app knows since the share was staged.
  int get asked => h.reader.calls - baseline;

  Future<T> io<T>(Future<T> Function() body) async =>
      (await tester.runAsync(body)) as T;

  Future<void> waitFor(bool Function() done) async {
    for (var i = 0; i < 400 && !done(); i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 5)),
      );
      await tester.pump();
    }
    expect(done(), isTrue, reason: 'the condition never held');
  }

  Future<void> idle([int rounds = 4]) async {
    for (var i = 0; i < rounds; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump();
    }
  }

  // A tap with no frame after it: the sheet is not rebuilt until [frame].
  Future<void> tapQuiet(Finder finder) =>
      io<void>(() async => tester.tap(finder));

  /// Waits, in real time and without a frame, until the decision has answered.
  Future<void> quiet() async {
    for (var i = 0; i < 400 && _working; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 5)),
      );
    }
    expect(_working, isFalse, reason: 'the decision never answered');
  }

  bool get _working =>
      decision.state == DecisionState.confirming ||
      decision.state == DecisionState.dismissing;

  Future<void> settled() async {
    await waitFor(
      () =>
          decision.state != DecisionState.confirming &&
          decision.state != DecisionState.dismissing,
    );
    await tester.pump();
  }

  Future<Harness> boot({Harness? restartOf}) async {
    final next = await io(
      () => Harness.open(
        executor: NativeDatabase(file),
        restartOf: restartOf,
        albumStep: true,
        watchEvery: const Duration(hours: 1),
      ),
    );
    boots.add(next);
    next.rig.area.onStep = (step) async {
      steps.add(step);
      await holds[step]?.future;
      if (fails.contains(step)) throw const FileSystemException('planted');
    };
    return next;
  }

  List<ShareItem> itemsOf(StagedShare s) => [
    for (final item in s.result.staged)
      ShareItem(
        id: item.id,
        name: item.displayName,
        size: item.size,
        copied: item.size,
      ),
  ];

  ShareDecision controllerFor(StagedShare s) =>
      ShareDecision(share: s, engine: h.engine);

  Widget sheetOf(ShareDecision d, StagedShare s) => d.sheet(
    accounts: accounts,
    albumsFor: (_) => h.rig.albums,
    items: itemsOf(s),
    networkAllowed: networkAllowed,
    initial: _ada.identity,
    now: sheetNow ?? h.rig.area.now,
  );

  /// Shows the sheet of [d] on a route, as the app will.
  Future<void> show(ShareDecision d, StagedShare s) async {
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        navigatorKey: navigator,
        theme: StubeTheme.light(),
        home: const Scaffold(body: Text('home')),
      ),
    );
    unawaited(
      navigator.currentState!.push(
        MaterialPageRoute<void>(builder: (_) => Scaffold(body: sheetOf(d, s))),
      ),
    );
    await tester.pumpAndSettle();
  }

  // Taps run in the real zone: what they start (the engine's run, its timers)
  // must not wait for the test's fake clock.
  Future<void> tap(Finder finder) async {
    await tester.runAsync(() => tester.tap(finder));
    await tester.pump();
  }

  /// The sheet [of]'s own Cancel, called as that (maybe old) widget holds it.
  Future<void> closeBy(ShareConfirmationSheet of) =>
      io<void>(() async => of.onDismiss());

  Future<void> back() async {
    await io(tester.binding.handlePopRoute);
    await tester.pump();
  }

  ShareConfirmationSheet get onScreen => tester.widget<ShareConfirmationSheet>(
    find.byType(ShareConfirmationSheet),
  );

  ShareConfirmation privately([ShareAccount account = _ada]) =>
      ShareConfirmation(
        identity: account.identity,
        destination: const PrivateDestination(),
        ack: null,
        cellular: false,
      );

  Future<ImportBatchRow?> row(String id) => io(() => h.rig.queue.batch(id));

  Future<int> rows() async => (await io(() => h.rig.queue.batches())).length;

  Directory batchDir(String id) =>
      Directory('${h.rig.area.accountDirectory.path}/$id');

  Map<String, Object?> manifest(String id) =>
      jsonDecode(File('${batchDir(id).path}/manifest.json').readAsStringSync())
          as Map<String, Object?>;

  String words() => tester.widget<StubeMessageBlock>(errors.first).message;
}

/// Runs [body] over a staged share and its sheet, then tears everything down.
Future<void> scenario(
  WidgetTester tester,
  Future<void> Function(Env e) body, {
  bool networkAllowed = true,
  List<ShareAccount> accounts = const [_ada],
  int size = 40,
  bool show = true,
}) async {
  final dir = Directory.systemTemp.createTempSync('stube-decision-');
  final e = Env(tester, dir, File('${dir.path}/queue.db'))
    ..networkAllowed = networkAllowed
    ..accounts = accounts;
  try {
    e.h = await e.boot();
    e.h.rig.albums.listings
      ..clear()
      ..[album] = const AlbumListing(
        id: album,
        role: 'owner',
        name: 'PLANTED-TITLE',
      )
      ..[notGlobal] = const AlbumListing(
        id: notGlobal,
        role: 'owner',
        name: 'PLANTED-TRIP',
      );
    e.h.bridge.items = 1;
    e.h.bridge.declared[0] = size;
    e.share = await e.io(e.h.stage);
    e.baseline = e.h.reader.calls;
    e.decision = e.controllerFor(e.share);
    if (show) await e.show(e.decision, e.share);
    await body(e);
  } finally {
    for (final path in [
      for (final b in e.boots) b.rig.area.accountDirectory.path,
    ]) {
      for (final sub
          in Directory(path).existsSync()
              ? Directory(path).listSync()
              : <FileSystemEntity>[]) {
        if (sub is Directory) unlock(sub.path);
      }
    }
    await e.io(() async {
      for (final b in e.boots.reversed) {
        await b.engine.whenIdle();
      }
      await e.boots.last.dispose();
    });
    dir.deleteSync(recursive: true);
  }
}

void main() {
  group('what the sheet sends', () {
    testWidgets(
      'the picked album, the acknowledgement and the mobile opt-in are kept',
      (tester) async {
        await scenario(tester, networkAllowed: false, (e) async {
          final later = e.h.rig.area.now().add(const Duration(seconds: 30));
          e.sheetNow = () => later;
          await e.show(e.decision, e.share);
          await e.tap(albumTile(album));
          await e.tap(ackBox);
          await e.tap(cellularSwitch);
          await e.tap(add);
          await e.settled();

          expect(e.decision.state, DecisionState.added);
          expect(e.decision.submission, Submission.queued);
          final row = (await e.row('b1'))!;
          expect(row.albumId, album);
          expect(row.albumRole, 'owner');
          expect(row.cellularOk, isTrue);
          final ack = AudienceAck.parse(row.albumAck)!;
          expect(ack.at, later, reason: "the person's own timestamp");
          expect(ack.albumId, album);
          final kept = e.manifest('b1')['choices']! as Map<String, Object?>;
          expect(kept['album'], album);
          expect(kept['cellular'], isTrue);
        });
      },
    );

    testWidgets('nothing chosen is private, Wi-Fi only and acknowledges '
        'nothing', (tester) async {
      await scenario(tester, networkAllowed: false, (e) async {
        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.added);
        final row = (await e.row('b1'))!;
        expect(row.albumId, isNull);
        expect(row.albumRole, isNull);
        expect(row.albumAck, isNull);
        expect(row.cellularOk, isFalse);
      });
    });

    testWidgets('an album without the acknowledgement cannot be added', (
      tester,
    ) async {
      await scenario(tester, (e) async {
        await e.tap(albumTile(album));

        expect(tester.widget<ButtonStyleButton>(add).onPressed, isNull);
        expect(e.asked, 0);
        expect(await e.rows(), 0);
        expect(e.manifest('b1')['phase'], 'unconfirmed');
      });
    });

    testWidgets('a confirmed share whose adoption waited is kept, not '
        'reported as failed, and adopted with its choices after a restart', (
      tester,
    ) async {
      await scenario(tester, (e) async {
        e.h.reader.next.addAll([
          view(),
          const SnapshotProblem(Ineligible.unavailable),
        ]);
        await e.tap(albumTile(album));
        await e.tap(ackBox);
        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.added);
        expect(e.decision.submission, isNull, reason: 'confirmed, not adopted');
        expect(e.decision.problem, isNull);
        expect(errors, findsNothing);
        expect(e.manifest('b1')['phase'], 'confirmed');
        expect(await e.rows(), 0);
        final calls = e.asked;
        expect(
          await e.io(() => e.decision.confirm(e.privately())),
          DecisionOutcome.closed,
        );
        expect(e.asked, calls, reason: 'a confirm is never re-run');

        await e.io(e.h.crash);
        final again = await e.boot(restartOf: e.h);
        again.reader.answer = view();
        final out = await e.io(again.engine.resumePending);

        expect(out, {'b1': Submission.queued});
        final row = (await e.io(() => again.rig.queue.batch('b1')))!;
        expect(row.albumId, album);
        expect(row.albumRole, 'owner');
        expect(AudienceAck.parse(row.albumAck)!.albumId, album);
      });
    });
  });

  group('bound to its share', () {
    testWidgets('another account picked in the sheet is refused, not '
        'redirected', (tester) async {
      await scenario(tester, accounts: const [_ada, _grace], (e) async {
        await e.tap(find.byKey(ValueKey(_grace.identity)));
        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.ready);
        expect(e.decision.problem!.retry, isTrue);
        expect(errors, findsOneWidget);
        expect(e.asked, 0, reason: 'nothing was submitted');
        expect(e.manifest('b1')['phase'], 'unconfirmed');
        expect(await e.rows(), 0);

        await e.tap(find.byKey(ValueKey(_ada.identity)));
        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.added);
        final row = (await e.row('b1'))!;
        expect(row.account, ada.account);
        expect(row.server, ada.server);
      });
    });

    testWidgets('an old sheet never confirms a replacement staged under the '
        'same batch id', (tester) async {
      await scenario(tester, (e) async {
        final old = e.onScreen;
        await e.io(() => e.h.rig.area.deleteBatch('b1'));
        e.h.rig.stagingWorld.advance(const Duration(minutes: 1));
        final restaged = await e.io(
          () => e.h.intake.gate.stage('b1', h1, 1, [streamed('s0', 40)]),
        );
        expect(restaged, isA<Staged>());

        await e.io(() async => old.onConfirm(e.privately()));
        await e.settled();

        expect(e.decision.state, DecisionState.ended);
        expect(e.manifest('b1')['phase'], 'unconfirmed');
        expect(e.batchDir('b1').existsSync(), isTrue);
        expect(await e.rows(), 0);
        expect(e.h.server.seen, isEmpty);
      });
    });

    testWidgets('an old sheet never deletes a replacement staged under the '
        'same batch id', (tester) async {
      await scenario(tester, (e) async {
        final old = e.onScreen;
        await e.io(() => e.h.rig.area.deleteBatch('b1'));
        e.h.rig.stagingWorld.advance(const Duration(minutes: 1));
        await e.io(
          () => e.h.intake.gate.stage('b1', h1, 1, [streamed('s0', 40)]),
        );
        final bytes = await e.io(e.h.rig.area.stagedBytes);
        final before = e.steps.length;

        await e.closeBy(old);
        await e.settled();

        expect(e.decision.state, DecisionState.ended);
        expect(e.steps.skip(before), isNot(contains('delete')));
        expect(e.batchDir('b1').existsSync(), isTrue);
        expect(await e.io(e.h.rig.area.stagedBytes), bytes);
        expect(e.manifest('b1')['phase'], 'unconfirmed');
      });
    });

    testWidgets('an old sheet touches no newer batch', (tester) async {
      await scenario(tester, (e) async {
        final old = e.onScreen;
        e.h.bridge.active = NativeShare(shareId: 2, itemCount: 1);
        final newer = await e.io(e.h.stage);
        expect(newer.batchId, 'b2');

        await e.io(() async => old.onConfirm(e.privately()));
        await e.settled();
        expect(e.decision.state, DecisionState.added);
        expect(e.manifest('b2')['phase'], 'unconfirmed');

        await e.closeBy(old);
        expect(e.batchDir('b2').existsSync(), isTrue);
        expect(await e.rows(), 1);
        expect((await e.row('b2')), isNull);
      });
    });

    testWidgets('an account switch under the open sheet refuses the decision '
        'and adopts nothing for anyone', (tester) async {
      await scenario(tester, (e) async {
        e.h.reader.answer = view(
          accounts: const [EligibleAccount(scope: grace, household: 'h1')],
          generation: 2,
        );
        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.ended);
        expect(e.decision.problem!.retry, isFalse);
        expect(errors, findsOneWidget);
        expect(tester.widget<ButtonStyleButton>(add).onPressed, isNull);
        expect(await e.rows(), 0);
        expect(e.batchDir('b1').existsSync(), isFalse, reason: 'unconfirmed');
        expect(e.h.server.seen, isEmpty);
        expect(await e.io(() => e.decision.dismiss()), DecisionOutcome.closed);
      });
    });

    testWidgets('a new epoch under the open sheet is refused and the old '
        'staging is not adopted into the new generation', (tester) async {
      await scenario(tester, (e) async {
        final queue = e.h.rig.queue;
        final start = await e.io(
          () => queue.beginTeardown(
            now: e.h.rig.clock,
            lease: const Duration(minutes: 5),
          ),
        );
        await e.io(() => queue.endSignOut(start.teardown!.token));
        await e.io(queue.recoverAfterSignIn);

        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.ended);
        expect(e.manifest('b1')['phase'], 'unconfirmed');
        expect(await e.rows(), 0);
        final next = e.h.rig.stagingWorld.area(ada, epoch: queue.epoch);
        expect(await e.io(next.pendingAdoption), isEmpty);
        expect(e.h.server.seen, isEmpty);
      });
    });
  });

  group('exactly one terminal action', () {
    testWidgets('a double tap on Add while the decision is held confirms '
        'once', (tester) async {
      await scenario(tester, (e) async {
        e.h.reader.hold = Completer<void>();
        await e.tap(add);
        await e.tap(add);
        expect(e.decision.state, DecisionState.confirming);
        expect(find.text('Adding'), findsOneWidget);
        expect(
          await e.io(() => e.decision.confirm(e.privately())),
          DecisionOutcome.busy,
        );
        await e.io(() async => e.onScreen.onConfirm(e.privately()));
        expect(e.asked, 1);

        e.h.reader.hold!.complete();
        await e.settled();

        expect(e.decision.state, DecisionState.added);
        expect(e.asked, 2, reason: 'one confirm, one adoption');
        expect(await e.rows(), 1);
      });
    });

    testWidgets('Add, then Cancel, the back button and a repeated dismissal '
        'while the share is held change nothing', (tester) async {
      await scenario(tester, (e) async {
        e.holds['adopt'] = Completer<void>();
        final sheet = e.onScreen;
        await e.tap(add);
        await e.waitFor(() => e.steps.contains('adopt'));
        expect(e.manifest('b1')['phase'], 'confirmed');

        await e.tap(cancel);
        await e.back();
        await tester.pump();
        await e.closeBy(sheet);
        expect(await e.io(() => e.decision.dismiss()), DecisionOutcome.busy);

        expect(e.steps, isNot(contains('delete')));
        expect(e.batchDir('b1').existsSync(), isTrue);
        e.holds['adopt']!.complete();
        await e.settled();

        expect(e.decision.state, DecisionState.added);
        expect(await e.rows(), 1);
        expect(e.steps.where((s) => s == 'delete'), isEmpty);
      });
    });

    testWidgets('Cancel, then Add while the delete is held, deletes once and '
        'confirms nothing', (tester) async {
      await scenario(tester, (e) async {
        e.holds['delete'] = Completer<void>();
        await e.tap(cancel);
        await e.waitFor(() => e.steps.contains('delete'));
        expect(e.decision.state, DecisionState.dismissing);

        await e.tap(add);
        await e.io(() async => e.onScreen.onConfirm(e.privately()));
        expect(
          await e.io(() => e.decision.confirm(e.privately())),
          DecisionOutcome.busy,
        );
        expect(await e.io(() => e.decision.dismiss()), DecisionOutcome.busy);
        e.holds['delete']!.complete();
        await e.settled();

        expect(e.decision.state, DecisionState.dismissed);
        expect(e.steps.where((s) => s == 'delete'), hasLength(1));
        expect(e.batchDir('b1').existsSync(), isFalse);
        expect(await e.io(e.h.rig.area.stagedBytes), 0);
        expect(e.asked, 0);
        expect(await e.rows(), 0);
        expect(e.h.server.seen, isEmpty);
        expect(e.albumWrites, isEmpty);
        expect(
          await e.io(() => e.decision.confirm(e.privately())),
          DecisionOutcome.closed,
        );
        expect(await e.io(() => e.decision.dismiss()), DecisionOutcome.closed);
      });
    });

    testWidgets('a pop of the route dismisses once however often it is '
        'repeated', (tester) async {
      await scenario(tester, (e) async {
        final sheet = e.onScreen;
        await e.back();
        await tester.pumpAndSettle();
        await e.settled();
        await e.closeBy(sheet);
        await e.closeBy(sheet);

        expect(e.decision.state, DecisionState.dismissed);
        expect(e.steps.where((s) => s == 'delete'), hasLength(1));
        expect(e.batchDir('b1').existsSync(), isFalse);
        expect(find.byType(ShareConfirmationSheet), findsNothing);
      });
    });

    testWidgets('a dismissal after another sheet confirmed the share deletes '
        'nothing', (tester) async {
      await scenario(tester, (e) async {
        e.h.reader.next.addAll([
          view(),
          const SnapshotProblem(Ineligible.unavailable),
        ]);
        await e.tap(add);
        await e.settled();
        expect(e.manifest('b1')['phase'], 'confirmed');

        final second = e.controllerFor(e.share);
        await e.show(second, e.share);
        await e.tap(cancel);
        await e.waitFor(() => second.state != DecisionState.dismissing);

        expect(second.state, DecisionState.ended);
        expect(e.steps, isNot(contains('delete')));
        expect(e.manifest('b1')['phase'], 'confirmed');
        expect(await e.io(e.h.rig.area.stagedBytes), greaterThan(0));
      });
    });

    testWidgets('Cancel deletes only this share and gives its bytes back', (
      tester,
    ) async {
      await scenario(tester, (e) async {
        e.h.bridge.active = NativeShare(shareId: 2, itemCount: 1);
        final other = await e.io(e.h.stage);
        expect(await e.io(e.h.rig.area.stagedBytes), 80);

        await e.tap(cancel);
        await e.settled();

        expect(e.decision.state, DecisionState.dismissed);
        expect(e.batchDir('b1').existsSync(), isFalse);
        expect(e.batchDir(other.batchId).existsSync(), isTrue);
        expect(await e.io(e.h.rig.area.stagedBytes), 40);
        expect(e.manifest('b2')['phase'], 'unconfirmed');
        expect(await e.rows(), 0);
        expect(e.h.server.seen, isEmpty);
        expect(e.albumWrites, isEmpty);
      });
    });
  });

  group('failures are shown and retried', () {
    void onlyWords(String text) {
      expect(text, isNot(contains('/')));
      expect(text, isNot(contains('IMG_')));
      expect(text, isNot(contains('PLANTED')));
      expect(text, isNot(contains('Exception')));
      expect(text, isNot(contains('b1')));
    }

    testWidgets('a refused choice is shown, the sheet stays open and the '
        'corrected choice is accepted', (tester) async {
      await scenario(tester, (e) async {
        await e.tap(albumTile(notGlobal));
        await e.tap(ackBox);
        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.ready);
        expect(errors, findsOneWidget);
        onlyWords(e.words());
        expect(find.byType(ShareConfirmationSheet), findsOneWidget);
        expect(e.manifest('b1')['phase'], 'unconfirmed');
        expect(await e.rows(), 0);

        await e.tap(privateTile);
        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.added);
        expect(e.decision.problem, isNull);
        expect(errors, findsNothing);
        final row = (await e.row('b1'))!;
        expect(row.albumId, isNull);
      });
    });

    testWidgets('a storage failure is shown and a retry after it works', (
      tester,
    ) async {
      if (isRoot()) return;
      await scenario(tester, (e) async {
        lock(e.batchDir('b1').path);
        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.ready);
        expect(e.decision.problem!.retry, isTrue);
        onlyWords(e.words());
        expect(e.manifest('b1')['phase'], 'unconfirmed');
        expect(await e.rows(), 0);

        unlock(e.batchDir('b1').path);
        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.added);
        expect(errors, findsNothing);
        expect(await e.rows(), 1);
      });
    });

    testWidgets('an error after the confirm landed is not called a failure, '
        'deleted or run again', (tester) async {
      await scenario(tester, (e) async {
        e.fails.add('adopt');
        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.added);
        expect(e.decision.problem, isNull);
        expect(errors, findsNothing);
        expect(e.manifest('b1')['phase'], 'confirmed');
        expect(await e.rows(), 0);
        final asked = e.asked;
        expect(
          await e.io(() => e.decision.confirm(e.privately())),
          DecisionOutcome.closed,
        );
        expect(await e.io(() => e.decision.dismiss()), DecisionOutcome.closed);
        expect(e.asked, asked);
        expect(e.steps, isNot(contains('delete')));

        e.fails.clear();
        final out = await e.io(e.h.engine.resumePending);
        expect(out, {'b1': Submission.queued});
      });
    });

    testWidgets('a deletion that failed is shown and Cancel works on the '
        'second try', (tester) async {
      await scenario(tester, (e) async {
        e.fails.add('delete');
        await e.tap(cancel);
        await e.settled();

        expect(e.decision.state, DecisionState.ready);
        expect(e.decision.problem!.retry, isTrue);
        onlyWords(e.words());
        expect(e.batchDir('b1').existsSync(), isTrue);
        expect(e.manifest('b1')['phase'], 'unconfirmed');

        e.fails.clear();
        await e.tap(cancel);
        await e.settled();

        expect(e.decision.state, DecisionState.dismissed);
        expect(e.batchDir('b1').existsSync(), isFalse);
        expect(await e.io(e.h.rig.area.stagedBytes), 0);
        expect(await e.rows(), 0);
      });
    });

    testWidgets('Cancel fails twice in a row, each time with a frame only '
        'after the answer, and the third try still reaches the gate', (
      tester,
    ) async {
      await scenario(tester, (e) async {
        int attempts() => e.steps.where((s) => s == 'delete').length;
        e.fails.add('delete');
        for (var failed = 1; failed <= 2; failed++) {
          await e.tapQuiet(cancel);
          await e.quiet();
          await tester.pump();

          expect(attempts(), failed);
          expect(e.decision.state, DecisionState.ready);
          expect(errors, findsOneWidget);
          onlyWords(e.words());
          expect(e.batchDir('b1').existsSync(), isTrue);
        }

        e.fails.clear();
        await e.tapQuiet(cancel);
        await e.quiet();
        await tester.pump();

        expect(attempts(), 3, reason: 'the third Cancel reached the gate');
        expect(e.decision.state, DecisionState.dismissed);
        expect(e.batchDir('b1').existsSync(), isFalse);
        expect(await e.io(e.h.rig.area.stagedBytes), 0);
        expect(await e.rows(), 0);
      });
    });

    testWidgets('Add is refused twice in a row, each time with a frame only '
        'after the answer, and the third try keeps the person\'s choices', (
      tester,
    ) async {
      await scenario(tester, (e) async {
        await e.tap(albumTile(notGlobal));
        await e.tap(ackBox);
        for (var refused = 1; refused <= 2; refused++) {
          await e.tapQuiet(add);
          await e.quiet();
          await tester.pump();

          expect(e.decision.state, DecisionState.ready);
          expect(errors, findsOneWidget);
          onlyWords(e.words());
          expect(e.manifest('b1')['phase'], 'unconfirmed');
          expect(await e.rows(), 0);
        }

        await e.tap(albumTile(album));
        await e.tap(ackBox);
        await e.tapQuiet(add);
        await e.quiet();
        await tester.pump();

        expect(e.decision.state, DecisionState.added);
        final row = (await e.row('b1'))!;
        expect(row.albumId, album);
        expect(AudienceAck.parse(row.albumAck)!.albumId, album);
      });
    });

    testWidgets('a manifest that cannot be read is shown and Add works once '
        'it can', (tester) async {
      await scenario(tester, (e) async {
        final file = File('${e.batchDir('b1').path}/manifest.json');
        final good = file.readAsStringSync();
        file.writeAsStringSync('{');
        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.ready);
        expect(e.decision.problem!.retry, isTrue);
        onlyWords(e.words());
        expect(await e.rows(), 0);

        file.writeAsStringSync(good);
        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.added);
        expect(errors, findsNothing);
      });
    });

    testWidgets('a reading of the app that fails at Add deleted the copies and '
        'offers no retry', (tester) async {
      await scenario(tester, (e) async {
        e.h.reader.answer = const SnapshotProblem(Ineligible.unavailable);
        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.ended);
        expect(e.decision.problem!.retry, isFalse);
        expect(e.batchDir('b1').existsSync(), isFalse);
        expect(tester.widget<ButtonStyleButton>(add).onPressed, isNull);
        expect(await e.rows(), 0);
      });
    });

    testWidgets('a share confirmed elsewhere is shown as decided and not '
        'submitted again', (tester) async {
      await scenario(tester, (e) async {
        await e.io(() => e.h.intake.gate.confirm(e.share));
        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.ended);
        expect(e.decision.problem!.retry, isFalse);
        onlyWords(e.words());
        expect(e.manifest('b1')['phase'], 'confirmed');
        expect(e.steps, isNot(contains('delete')));
        expect(await e.rows(), 0);
      });
    });
  });
}
