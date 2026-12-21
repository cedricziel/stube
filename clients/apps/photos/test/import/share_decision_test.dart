// The confirmation sheet's decisions reach the foreground import for ONE staged
// share (task 4.3e): bound to that share when the controller is made, exactly one
// terminal action, only its own unconfirmed staging deleted, failures shown in
// words and retried without losing a confirmed share. Real sheet, real staging,
// real queue (a file database), real gate and engine; only the transports are
// fake.

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/share_decision.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_intake.dart' show NativeShare;
import 'package:photos/import/share_sheet.dart';
import 'package:photos/import/staging_adoption.dart';

import 'share_decision_support.dart';
import 'share_intake_support.dart';
import 'support.dart';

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
      await scenario(tester, accounts: const [adaAccount, graceAccount], (
        e,
      ) async {
        await e.tap(find.byKey(ValueKey(graceAccount.identity)));
        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.ready);
        expect(e.decision.problem!.retry, isTrue);
        expect(errors, findsOneWidget);
        expect(e.asked, 0, reason: 'nothing was submitted');
        expect(e.manifest('b1')['phase'], 'unconfirmed');
        expect(await e.rows(), 0);

        await e.tap(find.byKey(ValueKey(adaAccount.identity)));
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

  group('the session ends under the sheet', () {
    testWidgets('an open sheet ends at once even when the copies cannot be '
        'deleted, and says nothing of having removed them', (tester) async {
      await scenario(tester, (e) async {
        e.fails.add('delete');

        await e.io(() => e.decision.sessionEnded());

        expect(e.decision.state, DecisionState.ended);
        expect(e.decision.endedFor, Ineligible.signedOut);
        expect(e.decision.problem!.retry, isFalse);
        expect(e.decision.problem!.words, isNot(contains('removed')));
        expect(e.steps.where((s) => s == 'delete'), hasLength(1));
        expect(e.batchDir('b1').existsSync(), isTrue, reason: 'still there');
        expect(await e.rows(), 0);
        expect(e.h.server.seen, isEmpty);
      });
    });

    testWidgets('a Cancel that is deleting is over at once, and its late '
        'answer, failed or not, changes nothing', (tester) async {
      await scenario(tester, (e) async {
        e.holds['delete'] = Completer<void>();
        e.fails.add('delete');
        await e.tap(cancel);
        await e.waitFor(() => e.steps.contains('delete'));
        expect(e.decision.state, DecisionState.dismissing);

        await e.io(() => e.decision.sessionEnded());
        expect(e.decision.state, DecisionState.ended);

        e.holds['delete']!.complete();
        await e.settled();

        expect(e.decision.state, DecisionState.ended);
        expect(e.decision.problem!.retry, isFalse);
        expect(e.steps.where((s) => s == 'delete'), hasLength(1));
        expect(await e.io(() => e.decision.dismiss()), DecisionOutcome.closed);
      });
    });

    testWidgets('an Add that is being confirmed is left to the engine, whose '
        'answer is the true one', (tester) async {
      await scenario(tester, (e) async {
        e.holds['adopt'] = Completer<void>();
        await e.tap(add);
        await e.waitFor(() => e.steps.contains('adopt'));
        expect(e.decision.state, DecisionState.confirming);

        await e.io(() => e.decision.sessionEnded());
        expect(e.decision.state, DecisionState.confirming);

        e.holds['adopt']!.complete();
        await e.settled();

        expect(e.decision.state, DecisionState.added);
      });
    });

    testWidgets('after a decision it does nothing', (tester) async {
      await scenario(tester, (e) async {
        await e.tap(cancel);
        await e.settled();
        expect(e.decision.state, DecisionState.dismissed);

        await e.io(() => e.decision.sessionEnded());

        expect(e.decision.state, DecisionState.dismissed);
      });
    });
  });

  group('what a host may read', () {
    testWidgets('deciding is true while Add or Cancel is being worked on and '
        'only then, though busy is true for Add alone', (tester) async {
      await scenario(tester, (e) async {
        expect(e.decision.deciding, isFalse);

        e.holds['delete'] = Completer<void>();
        await e.tap(cancel);
        await e.waitFor(() => e.steps.contains('delete'));
        expect(e.decision.state, DecisionState.dismissing);
        expect(e.decision.deciding, isTrue);
        expect(e.decision.busy, isFalse, reason: 'busy is Add\'s alone');

        e.holds['delete']!.complete();
        await e.settled();
        expect(e.decision.state, DecisionState.dismissed);
        expect(e.decision.deciding, isFalse);
      });
    });

    testWidgets('deciding holds across a held Add and ends with the terminal '
        'state', (tester) async {
      await scenario(tester, (e) async {
        e.holds['adopt'] = Completer<void>();
        await e.tap(add);
        await e.waitFor(() => e.steps.contains('adopt'));
        expect(e.decision.state, DecisionState.confirming);
        expect(e.decision.deciding, isTrue);
        expect(e.decision.busy, isTrue);

        e.holds['adopt']!.complete();
        await e.settled();
        expect(e.decision.state, DecisionState.added);
        expect(e.decision.deciding, isFalse);
      });
    });

    testWidgets('a failed Cancel is not deciding any more', (tester) async {
      await scenario(tester, (e) async {
        e.fails.add('delete');
        await e.tap(cancel);
        await e.settled();

        expect(e.decision.state, DecisionState.ready);
        expect(e.decision.deciding, isFalse);
      });
    });
  });

  group('why a share ended', () {
    testWidgets('a failed Cancel leaves the share open, with no end', (
      tester,
    ) async {
      await scenario(tester, (e) async {
        e.fails.add('delete');
        await e.tap(cancel);
        await e.settled();

        expect(e.decision.state, DecisionState.ready);
        expect(e.decision.endedFor, isNull);
      });
    });

    testWidgets('an ended share says why, as the reason and not as words', (
      tester,
    ) async {
      await scenario(tester, (e) async {
        await e.io(() => e.h.intake.gate.confirm(e.share));
        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.ended);
        expect(e.decision.endedFor, Ineligible.alreadyDecided);
      });
    });

    testWidgets('a share whose reading failed at Add ended for that, and a '
        'share added has no end', (tester) async {
      await scenario(tester, (e) async {
        e.h.reader.answer = const SnapshotProblem(Ineligible.unavailable);
        await e.tap(add);
        await e.settled();

        expect(e.decision.state, DecisionState.ended);
        expect(e.decision.endedFor, Ineligible.unavailable);
      });
      await scenario(tester, (e) async {
        await e.tap(add);
        await e.settled();
        expect(e.decision.state, DecisionState.added);
        expect(e.decision.endedFor, isNull);
      });
    });
  });
}
