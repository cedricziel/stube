// The gate deletes one share's own unconfirmed staging and nothing else
// (`ShareGate.discard`), and the engine says why a submission was refused
// (`ForegroundImport.submitDetailed`).

import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/staging_area.dart';

import 'foreground_support.dart';
import 'share_intake_support.dart';
import 'support.dart' show ada, grace;

void main() {
  late Directory dir;
  late Harness h;

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('stube-discard-');
    h = await Harness.open(
      executor: NativeDatabase(File('${dir.path}/queue.db')),
      watchEvery: const Duration(hours: 1),
    );
    h.bridge.items = 1;
    h.bridge.declared[0] = 40;
  });

  tearDown(() async {
    await h.engine.whenIdle();
    await h.dispose();
    dir.deleteSync(recursive: true);
  });

  Directory batchDir(String id) =>
      Directory('${h.rig.area.accountDirectory.path}/$id');

  group('discard', () {
    test('deletes the unconfirmed staging and gives its bytes back', () async {
      final share = await h.stage();

      expect(await h.intake.gate.discard(share), isA<Discarded>());

      expect(batchDir('b1').existsSync(), isFalse);
      expect(await h.rig.area.stagedBytes(), 0);
    });

    test('keeps a share another call confirmed', () async {
      final share = await h.stage();
      await h.intake.gate.confirm(share);

      final out = await h.intake.gate.discard(share);

      expect(out, isA<DiscardRefused>());
      expect((out as DiscardRefused).reason, Ineligible.alreadyDecided);
      expect(await h.rig.area.stagedBytes(), 40);
    });

    test('keeps a replacement staged under the same id', () async {
      final share = await h.stage();
      await h.rig.area.deleteBatch('b1');
      h.rig.stagingWorld.advance(const Duration(minutes: 1));
      await h.intake.gate.stage('b1', h1, 1, [streamed('s0', 40)]);

      final out = await h.intake.gate.discard(share);

      expect((out as DiscardRefused).reason, Ineligible.stagedMismatch);
      expect(batchDir('b1').existsSync(), isTrue);
      expect(await h.rig.area.stagedBytes(), 40);
    });

    test('keeps what the sign-out owns once the generation moved', () async {
      final share = await h.stage();
      final start = await h.rig.queue.beginTeardown(
        now: h.rig.clock,
        lease: const Duration(minutes: 5),
      );
      await h.rig.queue.endSignOut(start.teardown!.token);
      await h.rig.queue.recoverAfterSignIn();

      final out = await h.intake.gate.discard(share);

      expect((out as DiscardRefused).reason, Ineligible.generationChanged);
      expect(batchDir('b1').existsSync(), isTrue);
    });

    test(
      'refuses a share staged under another epoch or for another account',
      () async {
        final share = await h.stage();

        for (final area in [
          h.rig.stagingWorld.area(ada, epoch: h.rig.area.epoch + 1),
          h.rig.stagingWorld.area(grace, epoch: h.rig.area.epoch),
        ]) {
          final out = await ShareGate(
            read: h.reader.call,
            area: area,
          ).discard(share);

          expect((out as DiscardRefused).reason, Ineligible.stagedMismatch);
        }
        expect(batchDir('b1').existsSync(), isTrue);
      },
    );

    test('says so when there is nothing left to delete', () async {
      final share = await h.stage();
      await h.rig.area.deleteBatch('b1');

      final out = await h.intake.gate.discard(share);

      expect((out as DiscardRefused).reason, Ineligible.unavailable);
    });

    test(
      'reports a deletion that failed and succeeds when tried again',
      () async {
        final share = await h.stage();
        h.rig.area.onStep = (_) async => throw const FileSystemException('x');

        expect(await h.intake.gate.discard(share), isA<DiscardFailed>());
        expect(batchDir('b1').existsSync(), isTrue);

        h.rig.area.onStep = null;
        expect(await h.intake.gate.discard(share), isA<Discarded>());
      },
    );

    test('waits for a confirm that holds the share, then keeps it', () async {
      final share = await h.stage();
      final held = Completer<void>();
      final entered = Completer<void>();
      final slow = ShareGate(
        read: h.reader.call,
        area: h.rig.area,
        queue: h.rig.queue,
        afterFenceRead: () async {
          entered.complete();
          await held.future;
        },
      );
      final confirmed = slow.confirm(share);
      await entered.future.timeout(const Duration(seconds: 3));
      final discarded = h.intake.gate.discard(share);
      await Future<void>.delayed(const Duration(milliseconds: 20));
      expect(batchDir('b1').existsSync(), isTrue);
      held.complete();

      expect(await confirmed, isA<Confirmed>());
      final out = await discarded;
      expect((out as DiscardRefused).reason, Ineligible.alreadyDecided);
      expect(batchDir('b1').existsSync(), isTrue);
    });

    test('that gets there while a confirm still reads wins it', () async {
      final share = await h.stage();
      h.reader.hold = Completer<void>();
      final confirmed = h.intake.gate.confirm(share);
      await until(() => h.reader.calls > 0);
      final discarded = h.intake.gate.discard(share);
      await Future<void>.delayed(const Duration(milliseconds: 20));
      h.reader.hold!.complete();

      expect(await discarded, isA<Discarded>());
      expect(await confirmed, isA<ConfirmRefused>());
      expect(batchDir('b1').existsSync(), isFalse);
    });

    test('a discard first leaves a confirm nothing to confirm', () async {
      final share = await h.stage();
      h.rig.area.onStep = (step) async {
        if (step == 'delete') {
          await Future<void>.delayed(const Duration(milliseconds: 30));
        }
      };
      final discarded = h.intake.gate.discard(share);
      final confirmed = h.intake.gate.confirm(share);

      expect(await discarded, isA<Discarded>());
      expect(await confirmed, isA<ConfirmRefused>());
      expect(batchDir('b1').existsSync(), isFalse);
    });
  });

  group('submitDetailed', () {
    test('says a refusal was the choice, with nothing confirmed', () async {
      final share = await h.stage();

      final out = await h.engine.submitDetailed(
        share,
        choices: const ConfirmedChoices(albumId: 'not-global'),
      );

      expect(out.submission, Submission.refused);
      final refused = out.confirmation! as ConfirmRefused;
      expect(refused.reason, Ineligible.choiceStale);
      expect(refused.deleted, isFalse);
    });

    test(
      'says a confirmed share whose adoption waited was confirmed',
      () async {
        final share = await h.stage();
        h.reader.next.addAll([
          view(),
          const SnapshotProblem(Ineligible.unavailable),
        ]);

        final out = await h.engine.submitDetailed(share);

        expect(out.submission, Submission.refused);
        expect(out.confirmation, isA<Confirmed>());
      },
    );

    test('is what submit answers with', () async {
      final share = await h.stage();

      expect(await h.engine.submit(share), Submission.queued);
    });
  });
}
