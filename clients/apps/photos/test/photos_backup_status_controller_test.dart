import 'dart:async';

import 'package:drift/drift.dart'
    show
        ApplyInterceptor,
        OrderingTerm,
        QueryExecutor,
        QueryInterceptor,
        Value,
        driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_problem.dart' show StorageScope;
import 'package:photos/backup/backup_status_reader.dart';
import 'package:photos/backup/media_store_content.dart';
import 'package:photos/photos_backup_status.dart';
import 'package:photos/photos_backup_status_controller.dart';
import 'package:photos/photos_backup_status_screen.dart';
import 'package:photos/texts/backup_words_de.dart';
import 'package:stube_ui/stube_ui.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _otherScope = AccountScope(server: 'https://home.example', account: 'bo');
final _t0 = DateTime.utc(2026, 3, 1, 10);
const _hash =
    'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262';

AssetKey _key(String id, {String device = 'dev-1', String r = 'photo'}) =>
    AssetKey(deviceId: device, localId: id, resource: r);

ScannedResource _scanned(String id, {String r = 'photo', DateTime? at}) =>
    ScannedResource(
      localId: id,
      resource: r,
      modifiedAt: at ?? _t0,
      takenAt: at ?? DateTime(2026, 2, 28, 12),
    );

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupLedger ledger;

  Future<BackupLedger> open(
    AccountScope scope, {
    String device = 'dev-1',
    _Gate? gate,
  }) async {
    final memory = NativeDatabase.memory();
    final l = await BackupLedger.open(
      gate == null ? memory : memory.interceptWith(gate),
      scope,
    );
    await l.registerDevice(
      id: device,
      owner: scope,
      household: 'h1',
      name: 'iPhone',
      createdAt: _t0,
    );
    return l;
  }

  setUp(() async => ledger = await open(_scope));
  tearDown(() => ledger.close());

  Future<void> scan(List<String> ids, {String device = 'dev-1'}) => ledger
      .recordScan(device, [for (final id in ids) _scanned(id)])
      .then((_) {});

  /// Drives [id] through three failed attempts, as the engine does.
  Future<void> fail(
    String id, {
    String problem = 'read-failed',
    String device = 'dev-1',
  }) async {
    final key = _key(id, device: device);
    for (var i = 0; i < BackupLedger.maxAttempts; i++) {
      await ledger.markHashing(key);
      await ledger.recordFailure(key, problem: problem);
    }
  }

  Future<void> finish(String id) async {
    final key = _key(id);
    await ledger.markHashing(key);
    await ledger.recordHash(key, blake3: _hash, size: 42);
    await ledger.markUploading(key);
    await ledger.markLinking(key);
    await ledger.markDone(
      key,
      fileId: 'stube:files:file:$id',
      fileName: '$id.HEIC',
    );
  }

  Future<void> completedRun({String? stopReason}) async {
    final id = await ledger.startRun(trigger: 'user', at: _t0);
    await ledger.endRun(
      id,
      at: _t0.add(const Duration(minutes: 3)),
      uploaded: 0,
      skipped: 0,
      failed: 0,
      bytes: 0,
      stopReason: stopReason,
    );
  }

  Future<PhotosBackupStatus> read({
    int limit = 50,
    Future<int?> Function()? sent,
  }) async {
    final c = PhotosBackupStatusController(
      ledger: ledger,
      deviceId: 'dev-1',
      listLimit: limit,
      sentConfirming: sent,
    );
    await c.refresh();
    final status = c.status.value!;
    c.dispose();
    return status;
  }

  group('what the ledger says', () {
    test('a_refused_sign_in_is_said_until_a_run_goes_through', () async {
      await scan(['A']);
      await completedRun(stopReason: 'sign-in-refused');

      final refused = await read();
      expect(
        (refused.phase, refused.hold),
        (PhotosBackupPhase.paused, PhotosBackupHold.signInRefused),
      );
      expect(
        refused.mainAction(automatic: true),
        PhotosBackupMainAction.backUp,
      );

      await completedRun();

      expect((await read()).hold, isNull);
    });

    test('an_unread_shared_item_does_not_blame_the_server', () async {
      await scan(['A']);
      await ledger.holdShared(_key('A'), now: DateTime.now().toUtc());

      final status = await read();

      expect(status.unreadSharedCount, 1);
      expect(status.waiting.single.hold, PhotosBackupHold.unreadableShared);
    });

    test('items_the_phone_mixed_up_are_counted_and_not_listed', () async {
      await scan(['A', 'B', 'C']);
      final now = DateTime.now().toUtc();
      await ledger.holdShared(_key('A'), now: now, mixedUp: true);
      await ledger.holdShared(_key('B'), now: now, mixedUp: true);
      await ledger.holdShared(_key('C'), now: now);

      final status = await read();

      expect(status.mixedUpCount, 2);
      expect(status.unreadSharedCount, 3);
      expect(status.waiting.single.id, startsWith('C'));
      expect(status.isAllConfirmed, isFalse);
    });

    test('a ledger that never scanned is unknown, not up to date', () async {
      final status = await read();

      expect(status.phase, PhotosBackupPhase.unknown);
      expect(status.isClean, isFalse);
      expect(status.lastRun, isNull);
      expect(status.waitingCount, 0);
      expect(status.failedCount, 0);
    });

    test('rows without a run that ran to its end are still unknown', () async {
      await scan(['A']);
      await finish('A');
      await completedRun(stopReason: 'offline');

      final status = await read();

      expect(status.phase, PhotosBackupPhase.unknown);
      expect(status.isClean, isFalse);
    });

    test(
      'everything done after a completed run is the one clean state',
      () async {
        await scan(['A', 'B']);
        await finish('A');
        await finish('B');
        await completedRun();

        final status = await read();

        expect(status.phase, PhotosBackupPhase.idle);
        expect(status.isClean, isTrue);
        expect(status.lastRun, _t0.add(const Duration(minutes: 3)).toLocal());
      },
    );

    test('an empty library after a completed run is up to date', () async {
      await completedRun();

      expect((await read()).isClean, isTrue);
    });

    test(
      'the newest run decides: a later early stop is unknown again',
      () async {
        await scan(['A']);
        await finish('A');
        await completedRun();
        await completedRun(stopReason: 'cancelled');

        expect((await read()).phase, PhotosBackupPhase.unknown);
      },
    );

    test(
      'failed and waiting rows are counted and worded, never success',
      () async {
        await scan(['A', 'B', 'C', 'D', 'E']);
        await fail('A', problem: 'digest-mismatch');
        await ledger.markHashing(_key('B'));
        await ledger.recordFailure(_key('B'), problem: 'read-failed');
        await ledger.markHashing(_key('D'));
        await ledger.markSkipped(_key('D'), problem: 'payload-too-large');
        await completedRun();

        final status = await read();

        expect(status.isClean, isFalse);
        expect(status.failedCount, 1);
        expect(status.waitingCount, 4);
        expect(
          status.failed.single.reason,
          'This photo arrived damaged, so Stube did not keep it.',
        );
        final holds = {
          for (final w in [...status.waiting, ...status.tooLarge])
            w.id.split('|').first: w.hold,
        };
        expect(holds['B'], PhotosBackupHold.retrying);
        expect(holds['C'], PhotosBackupHold.notStarted);
        expect(holds['D'], PhotosBackupHold.tooLarge);
        expect(holds['E'], PhotosBackupHold.notStarted);
        expect(status.tooLargeCount, 1);
      },
    );

    test('a too-large item is named however many newer ones wait', () async {
      await ledger.recordScan('dev-1', [
        _scanned('OLD', at: DateTime(2020)),
        for (var i = 0; i < 60; i++) _scanned('N$i', at: DateTime(2026)),
      ]);
      await ledger.markHashing(_key('OLD'));
      await ledger.markSkipped(_key('OLD'), problem: 'payload-too-large');

      final status = await read();

      expect(status.tooLarge.map((i) => i.id.split('|').first), ['OLD']);
      expect(
        status.waiting.where((i) => i.hold == PhotosBackupHold.tooLarge),
        isEmpty,
      );
      expect(status.waitingCount, 61);
      expect(status.tooLargeCount, 1);
    });

    test('rows in flight with no run going are waiting, not hidden', () async {
      await scan(['A']);
      await ledger.markHashing(_key('A'));

      final status = await read();

      expect(status.waitingCount, 1);
      expect(status.waiting.single.hold, PhotosBackupHold.notStarted);
    });

    test(
      'items sent and not confirmed are counted apart, still waiting',
      () async {
        await scan(['A', 'B']);
        await ledger.markHashing(_key('A'));

        final status = await read(sent: () async => 1);

        expect(status.sentCount, 1);
        expect(status.waitingCount, 2, reason: 'sent is not backed up');
        expect(status.isClean, isFalse);
      },
    );

    test('a count that cannot be asked shows no sent items', () async {
      await scan(['A']);

      expect(
        (await read(sent: () async => throw StateError('no'))).sentCount,
        0,
      );
      expect((await read(sent: () async => null)).sentCount, 0);
    });

    test('a code the screen has no words for gets a plain sentence', () async {
      await scan(['A', 'B']);
      await fail('A', problem: 'weird-code');
      await fail('B', problem: 'claim-lost');

      final reasons = {for (final f in (await read()).failed) f.id: f.reason};

      expect(reasons['A|photo'], 'This photo couldn’t be backed up.');
      expect(reasons['B|photo'], 'Stube couldn’t finish saving this photo.');
      for (final reason in reasons.values) {
        expect(reason, isNot(contains('weird')));
        expect(reason, isNot(contains('claim-lost')));
      }
    });

    test('lists are bounded and the counts stay exact', () async {
      final ids = [for (var i = 0; i < 12; i++) 'IMG_$i'];
      await scan(ids);
      for (final id in ids.take(7)) {
        await fail(id);
      }

      final status = await read(limit: 3);

      expect(status.failedCount, 7);
      expect(status.failed, hasLength(3));
      expect(status.waitingCount, 5);
      expect(status.waiting, hasLength(3));
    });

    test('rows name their kind and day, not a platform id', () async {
      await ledger.recordScan('dev-1', [_scanned('opaque/L0/001', r: 'video')]);
      final key = _key('opaque/L0/001', r: 'video');
      for (var i = 0; i < 3; i++) {
        await ledger.markHashing(key);
        await ledger.recordFailure(key, problem: 'read-failed');
      }

      final name = (await read()).failed.single.name;

      expect(name, 'Video, 2026-02-28');
    });

    test('a second device of the account is never mixed in', () async {
      await ledger.registerDevice(
        id: 'dev-2',
        owner: _scope,
        household: 'h1',
        name: 'iPad',
        createdAt: _t0,
      );
      await scan(['A']);
      await ledger.recordScan('dev-2', [_scanned('Z1'), _scanned('Z2')]);
      await fail('Z1', device: 'dev-2');
      await completedRun();

      final status = await read();

      expect(status.failedCount, 0);
      expect(status.waitingCount, 1);
      // A run is not recorded per device, so with two devices none is claimed for this one.
      expect(status.lastRun, isNull);
      expect(status.isClean, isFalse);
    });

    test('an unknown device is refused, not read as empty', () async {
      final c = PhotosBackupStatusController(ledger: ledger, deviceId: 'nope');
      addTearDown(c.dispose);

      await c.refresh();

      expect(c.status.value!.phase, PhotosBackupPhase.unreadable);
    });

    test('a closed ledger reads as unreadable, not as empty', () async {
      final closed = await open(_otherScope);
      final c = PhotosBackupStatusController(ledger: closed, deviceId: 'dev-1');
      addTearDown(c.dispose);
      await closed.close();

      await c.refresh();

      expect(c.status.value!.phase, PhotosBackupPhase.unreadable);
      expect(c.status.value!.isClean, isFalse);
    });
  });

  group('retry failed', () {
    Future<List<AssetRow>> rows({String device = 'dev-1'}) =>
        (ledger.database.select(ledger.database.assets)
              ..where((a) => a.deviceId.equals(device))
              ..orderBy([(a) => OrderingTerm.asc(a.localId)]))
            .get();

    Future<void> failAfterUpload(String id, {String device = 'dev-1'}) async {
      final key = _key(id, device: device);
      for (var i = 0; i < BackupLedger.maxAttempts; i++) {
        await ledger.markHashing(key);
        await ledger.recordHash(key, blake3: _hash, size: 42);
        await ledger.markUploading(key);
        await ledger.saveUploadState(
          key,
          blake3: _hash,
          size: 42,
          idemKey: 'idem-$id',
          uploadUrl: 'https://home.example/u/$id',
        );
        await ledger.recordFailure(key, problem: 'digest-mismatch');
      }
    }

    test(
      'requeues only failed rows and changes nothing else about them',
      () async {
        await ledger.bindRootFolder('dev-1', 'stube:files:folder:1');
        await scan(['A', 'B', 'C', 'D', 'E']);
        await failAfterUpload('A');
        await finish('B');
        await ledger.markHashing(_key('D'));
        await ledger.markSkipped(_key('D'), problem: 'payload-too-large');
        await ledger.markHashing(_key('E'));
        await ledger.recordHash(_key('E'), blake3: _hash, size: 42);
        await ledger.markUploading(_key('E'));
        final before = {for (final r in await rows()) r.localId: r};
        final device = await ledger.devices();
        expect(before['A']!.status, 'failed');

        expect(await ledger.retryFailed('dev-1', includeVideos: true), 1);

        final after = {for (final r in await rows()) r.localId: r};
        expect(after['A']!.status, 'pending');
        expect(after['A']!.attempts, 0);
        expect(after['A']!.lastProblem, isNull);
        // The hash and the upload it holds stay: the next run resumes, it does not start over.
        expect(
          after['A'],
          before['A']!.copyWith(
            status: 'pending',
            attempts: 0,
            lastProblem: const Value(null),
          ),
        );
        for (final id in ['B', 'C', 'D', 'E']) {
          expect(after[id], before[id], reason: id);
        }
        expect(await ledger.devices(), device);
      },
    );

    test('a second device keeps its failures', () async {
      await ledger.registerDevice(
        id: 'dev-2',
        owner: _scope,
        household: 'h1',
        name: 'iPad',
        createdAt: _t0,
      );
      await scan(['A']);
      await fail('A');
      await ledger.recordScan('dev-2', [_scanned('Z')]);
      await fail('Z', device: 'dev-2');
      final other = await rows(device: 'dev-2');

      expect(await ledger.retryFailed('dev-1', includeVideos: true), 1);

      expect(await rows(device: 'dev-2'), other);
      expect((await rows(device: 'dev-2')).single.status, 'failed');
    });

    test('a repeated retry moves nothing', () async {
      await scan(['A', 'B']);
      await fail('A');
      expect(await ledger.retryFailed('dev-1', includeVideos: true), 1);
      final settled = await rows();

      expect(await ledger.retryFailed('dev-1', includeVideos: true), 0);

      expect(await rows(), settled);
    });

    test(
      'a row that changed since it was shown as failed is left alone',
      () async {
        await scan(['A']);
        await fail('A');
        // The photo was edited and scanned again after the screen was drawn.
        await ledger.recordScan('dev-1', [
          _scanned('A', at: _t0.add(const Duration(days: 1))),
        ]);
        final edited = await rows();
        expect(edited.single.status, 'pending');

        expect(await ledger.retryFailed('dev-1', includeVideos: true), 0);

        expect(await rows(), edited);
      },
    );

    test('an unknown device is refused and nothing is written', () async {
      await scan(['A']);
      await fail('A');
      final before = await rows();

      await expectLater(
        ledger.retryFailed('nope', includeVideos: true),
        throwsA(isA<LedgerUnknownDevice>()),
      );

      expect(await rows(), before);
    });

    test('is all or nothing when one row cannot be moved', () async {
      await scan(['A', 'B', 'C']);
      for (final id in ['A', 'B', 'C']) {
        await fail(id);
      }
      await ledger.database.customStatement(
        "CREATE TRIGGER stop BEFORE UPDATE ON asset WHEN NEW.local_id = 'C' "
        "BEGIN SELECT RAISE(ABORT, 'refused'); END",
      );
      final before = await rows();

      await expectLater(
        ledger.retryFailed('dev-1', includeVideos: true),
        throwsA(isA<LedgerWriteFailed>()),
      );

      expect(await rows(), before);
      expect(before.map((r) => r.status), everyElement('failed'));
    });
  });

  group('the controller', () {
    late PhotosBackupStatusController controller;

    setUp(() async {
      await scan(['A', 'B', 'C']);
      await fail('A');
      await fail('B', problem: 'source-changed');
      controller = PhotosBackupStatusController(
        ledger: ledger,
        deviceId: 'dev-1',
      );
      await controller.refresh();
    });
    tearDown(() => controller.dispose());

    test('starts empty until it has read', () async {
      final fresh = PhotosBackupStatusController(
        ledger: ledger,
        deviceId: 'dev-1',
      );
      addTearDown(fresh.dispose);

      expect(fresh.status.value, isNull);
    });

    test('retry requeues the failed items and shows them as waiting', () async {
      expect(controller.status.value!.failedCount, 2);
      final seen = <bool>[];
      controller.status.addListener(
        () => seen.add(controller.status.value!.retryingFailed),
      );

      await controller.retryFailed();

      final status = controller.status.value!;
      expect(seen.first, isTrue);
      expect(status.retryingFailed, isFalse);
      expect(status.retryError, isFalse);
      expect(status.failedCount, 0);
      expect(status.waitingCount, 3);
      expect(status.isClean, isFalse);
    });

    test('a retry the ledger refuses says so and keeps the failures', () async {
      await ledger.database.customStatement(
        'CREATE TRIGGER stop BEFORE UPDATE ON asset '
        "BEGIN SELECT RAISE(ABORT, 'refused'); END",
      );

      await controller.retryFailed();

      final status = controller.status.value!;
      expect(status.retryError, isTrue);
      expect(status.retryingFailed, isFalse);
      expect(status.failedCount, 2);
    });

    test('a later read clears the retry error', () async {
      await ledger.database.customStatement(
        'CREATE TRIGGER stop BEFORE UPDATE ON asset '
        "BEGIN SELECT RAISE(ABORT, 'refused'); END",
      );
      await controller.retryFailed();
      await ledger.database.customStatement('DROP TRIGGER stop');

      await controller.refresh();

      expect(controller.status.value!.retryError, isFalse);
    });

    test('a second read shows what changed since the first', () async {
      await controller.refresh();
      await ledger.recordScan('dev-1', [_scanned('Q')]);
      await controller.refresh();

      expect(controller.status.value!.waitingCount, 2);
    });

    test('a second tap while a retry is under way does nothing', () async {
      final gate = _Gate();
      final gated = await open(
        const AccountScope(server: 'https://home.example', account: 'cy'),
        gate: gate,
      );
      addTearDown(gated.close);
      await gated.recordScan('dev-1', [_scanned('A')]);
      await gated.markHashing(_key('A'));
      for (var i = 1; i < BackupLedger.maxAttempts; i++) {
        await gated.recordFailure(_key('A'), problem: 'read-failed');
        await gated.markHashing(_key('A'));
      }
      await gated.recordFailure(_key('A'), problem: 'read-failed');
      final c = PhotosBackupStatusController(ledger: gated, deviceId: 'dev-1');
      addTearDown(c.dispose);
      await c.refresh();
      gate.updates = 0;
      gate.hold = Completer<void>();

      final first = c.retryFailed();
      await Future<void>.delayed(const Duration(milliseconds: 20));
      await c.retryFailed();
      expect(c.status.value!.retryingFailed, isTrue);
      gate.hold!.complete();
      await first;

      expect(gate.updates, 1);
      expect(c.status.value!.failedCount, 0);
      expect(c.status.value!.retryingFailed, isFalse);
    });

    test('a read that ends after the session ended changes nothing', () async {
      final other = await open(_otherScope);
      addTearDown(other.close);
      await other.recordScan('dev-1', [_scanned('N1'), _scanned('N2')]);
      final next = PhotosBackupStatusController(
        ledger: other,
        deviceId: 'dev-1',
      );
      addTearDown(next.dispose);

      final late = controller.refresh();
      controller.dispose();
      await next.refresh();
      await late;

      expect(next.status.value!.waitingCount, 2);
      expect(next.status.value!.failedCount, 0);
    });

    test('a retry asked after the session ended writes nothing', () async {
      final before = await ledger.database.select(ledger.database.assets).get();
      controller.dispose();

      await controller.retryFailed();

      expect(
        await ledger.database.select(ledger.database.assets).get(),
        before,
      );
    });

    test(
      'a sign-out that closes the ledger mid-read is not an error',
      () async {
        final late = controller.refresh();
        controller.dispose();
        await ledger.close();

        await expectLater(late, completes);
      },
    );
  });

  group('runs, pauses and waits', () {
    final at = DateTime.utc(2026, 4, 20, 12);
    final until = at.add(const Duration(minutes: 20));

    Future<PhotosBackupStatus> readAt(
      DateTime now, {
      int limit = 50,
      String device = 'dev-1',
    }) async {
      final c = PhotosBackupStatusController(
        ledger: ledger,
        deviceId: device,
        listLimit: limit,
        now: () => now,
      );
      await c.refresh();
      final status = c.status.value!;
      c.dispose();
      return status;
    }

    Future<AssetKey> uploading(String id) async {
      final key = _key(id);
      await ledger.markHashing(key);
      await ledger.recordHash(key, blake3: _hash, size: 42);
      await ledger.markUploading(key);
      return key;
    }

    test('a started run that never ended hides an older success', () async {
      await scan(['A']);
      await finish('A');
      await completedRun();
      await ledger.startRun(
        trigger: 'user',
        at: _t0.add(const Duration(days: 1)),
      );

      final status = await read();

      expect(status.phase, PhotosBackupPhase.unknown);
      expect(status.isClean, isFalse);
      // The earlier success is still a fact and is still shown as the last backup.
      expect(status.lastRun, _t0.add(const Duration(minutes: 3)).toLocal());
    });

    test(
      'the run that ends later without a stop reason makes it clean again',
      () async {
        await scan(['A']);
        await finish('A');
        await completedRun();
        final id = await ledger.startRun(trigger: 'user', at: _t0);
        expect((await read()).isClean, isFalse);
        await ledger.endRun(
          id,
          at: _t0.add(const Duration(hours: 1)),
          uploaded: 0,
          skipped: 0,
          failed: 0,
          bytes: 0,
        );

        expect((await read()).isClean, isTrue);
      },
    );

    test('an interrupted run with items left still lists them', () async {
      await scan(['A', 'B']);
      await finish('A');
      await completedRun();
      await ledger.startRun(trigger: 'user', at: _t0);

      final status = await read();

      expect(status.isClean, isFalse);
      expect(status.waitingCount, 1);
    });

    test('a full store pauses the backup until its recheck time', () async {
      await scan(['A']);
      await finish('A');
      await completedRun();
      await ledger.pauseForStorage(
        'dev-1',
        StorageScope.household,
        recheckAt: until,
      );

      final before = await readAt(until.subtract(const Duration(seconds: 1)));

      expect(before.phase, PhotosBackupPhase.paused);
      expect(before.hold, PhotosBackupHold.storageFullHousehold);
      expect(before.retryNotBefore, until.toLocal());
      expect(before.isClean, isFalse);
    });

    test('at the recheck time the pause no longer holds', () async {
      await scan(['A', 'B']);
      await finish('A');
      await ledger.pauseForStorage(
        'dev-1',
        StorageScope.account,
        recheckAt: until,
      );

      for (final now in [until, until.add(const Duration(hours: 5))]) {
        final status = await readAt(now);
        expect(status.phase, isNot(PhotosBackupPhase.paused), reason: '$now');
        expect(status.hold, isNull);
        expect(status.retryNotBefore, isNull);
        expect(status.waitingCount, 1);
        expect(status.isClean, isFalse);
      }
    });

    test('each exhausted scope has its own words', () async {
      await scan(['A']);
      final seen = <StorageScope, PhotosBackupHold?>{};
      for (final scope in StorageScope.values) {
        await ledger.clearStoragePause('dev-1');
        await ledger.pauseForStorage('dev-1', scope, recheckAt: until);
        seen[scope] = (await readAt(at)).hold;
      }

      expect(seen, {
        StorageScope.account: PhotosBackupHold.storageFullAccount,
        StorageScope.household: PhotosBackupHold.storageFullHousehold,
        StorageScope.instance: PhotosBackupHold.storageFullInstance,
        StorageScope.unknown: PhotosBackupHold.storageFull,
      });
    });

    test("another device's pause is not this device's", () async {
      await ledger.registerDevice(
        id: 'dev-2',
        owner: _scope,
        household: 'h1',
        name: 'iPad',
        createdAt: _t0,
      );
      await scan(['A']);
      await ledger.pauseForStorage(
        'dev-2',
        StorageScope.account,
        recheckAt: until,
      );

      final mine = await readAt(at);
      final theirs = await readAt(at, device: 'dev-2');

      expect(mine.phase, isNot(PhotosBackupPhase.paused));
      expect(theirs.phase, PhotosBackupPhase.paused);
    });

    test(
      'with no run going an item the server held back is still waiting, with '
      'no time and no promise',
      () async {
        await scan(['A', 'B']);
        final key = await uploading('A');
        final row = (await ledger.asset(key))!;
        await ledger.deferItem(key, until, ifGeneration: row.generation!);

        final before = await readAt(until.subtract(const Duration(seconds: 1)));
        final a = before.waiting.firstWhere((w) => w.id == 'A|photo');
        final b = before.waiting.firstWhere((w) => w.id == 'B|photo');

        expect(a.hold, PhotosBackupHold.stillWaiting);
        expect(a.retryAt, isNull);
        expect(a.hold.itemLabel, 'Still waiting. “Back up now” continues.');
        expect(b.hold, PhotosBackupHold.notStarted);
        expect(b.retryAt, isNull);
        expect(before.isClean, isFalse);
      },
    );

    test(
      'an item whose wait is over is ready, not waiting for the server',
      () async {
        await scan(['A']);
        final key = await uploading('A');
        await ledger.deferItem(
          key,
          until,
          ifGeneration: (await ledger.asset(key))!.generation!,
        );

        for (final now in [until, until.add(const Duration(minutes: 1))]) {
          final item = (await readAt(now)).waiting.single;
          expect(item.hold, PhotosBackupHold.notStarted, reason: '$now');
          expect(item.retryAt, isNull);
        }
      },
    );

    test('a row that could not be read says why', () async {
      await scan(['A', 'B', 'C']);
      for (final (id, problem) in [
        ('A', OriginalWait.location.problem),
        ('B', OriginalWait.unreadable.problem),
        ('C', null),
      ]) {
        await ledger.markHashing(_key(id));
        await ledger.noteWaiting(_key(id), problem);
      }

      final rows = (await readAt(at)).waiting;
      PhotosBackupHold holdOf(String id) =>
          rows.firstWhere((w) => w.id == '$id|photo').hold;

      expect(holdOf('A'), PhotosBackupHold.waitingForLocation);
      expect(holdOf('B'), PhotosBackupHold.unreadableOriginal);
      expect(holdOf('C'), PhotosBackupHold.notStarted);
    });

    test('a row is named and coded in the language asked for', () async {
      await scan(['A']);
      await ledger.markHashing(_key('A'));
      await ledger.noteWaiting(_key('A'), 'original-icloud:Cloud.81');
      final controller = PhotosBackupStatusController(
        ledger: ledger,
        deviceId: 'dev-1',
        now: () => at,
        words: () => const GermanBackupWords(),
      );
      addTearDown(controller.dispose);
      await controller.refresh();

      final row = controller.status.value!.waiting.single;
      expect(row.name, matches(RegExp(r'^Foto, \d\d\.\d\d\.\d{4}$')));
      expect(row.detail, 'Fehlercode: Cloud.81');
    });

    test('a row stuck three times can be left out and taken back', () async {
      await scan(['A', 'B']);
      await ledger.markHashing(_key('A'));
      for (var i = 0; i < BackupLedger.maxAttempts; i++) {
        await ledger.noteWaiting(_key('A'), 'original-edit');
      }
      final controller = PhotosBackupStatusController(
        ledger: ledger,
        deviceId: 'dev-1',
        now: () => at,
      );
      addTearDown(controller.dispose);
      await controller.refresh();
      PhotosBackupStatus now() => controller.status.value!;
      final stuck = now().waiting.firstWhere((w) => w.id == 'A|photo');
      expect((stuck.canLeaveOut, stuck.canUseOriginal), (true, true));

      await controller.leaveOut('A|photo');

      expect(now().leftOutCount, 1);
      expect(now().waiting.map((w) => w.id), ['B|photo']);
      expect(now().waitingCount, 2);
      expect(now().stillToSend, 1);

      await controller.leaveOut('A|photo', back: true);

      expect(now().leftOutCount, 0);
      expect(now().waiting, hasLength(2));
    });

    Future<PhotosBackupWaitingItem> waitedThrice(String problem) async {
      for (var i = 0; i < BackupLedger.maxAttempts; i++) {
        await ledger.noteWaiting(_key('A'), problem);
      }
      final controller = PhotosBackupStatusController(
        ledger: ledger,
        deviceId: 'dev-1',
        now: () => at,
      );
      addTearDown(controller.dispose);
      await controller.refresh();
      return controller.status.value!.waiting.single;
    }

    test('an unreadable row with a system code can be left out', () async {
      await scan(['A']);
      await ledger.markHashing(_key('A'));

      final row = await waitedThrice('original-unavailable:other');

      expect(row.hold, PhotosBackupHold.unreadableOriginal);
      expect(row.canLeaveOut, isTrue);
    });

    test('a chosen original still says why and can be left out', () async {
      await scan(['A']);
      await ledger.markHashing(_key('A'));
      await ledger.chooseOriginal(_key('A'));

      final row = await waitedThrice('original-icloud:Cloud.82');

      expect(row.hold, PhotosBackupHold.originalCloud);
      expect(row.detail, contains('Cloud.82'));
      expect((row.canLeaveOut, row.canUseOriginal), (true, false));
    });

    test('an item with a linked file is not offered its original', () async {
      await scan(['A']);
      await ledger.markHashing(_key('A'));
      await ledger.recordHash(_key('A'), blake3: 'a' * 64, size: 1);
      await ledger.markUploading(_key('A'));
      await ledger.markLinking(_key('A'));
      await ledger.markDone(
        _key('A'),
        fileId: 'stube:files:file:A',
        fileName: 'A.HEIC',
      );
      await ledger.recordScan('dev-1', [
        _scanned('A', at: _t0.add(const Duration(days: 1))),
      ]);
      await ledger.markHashing(_key('A'));

      final row = await waitedThrice('original-edit');

      expect((row.canLeaveOut, row.canUseOriginal), (true, false));
    });

    test('a row keeps why it could not be read, and an unknown code', () async {
      const problems = {
        'A': 'original-offline',
        'B': 'original-phone-full',
        'C': 'original-icloud:CloudPhotoLibraryErrorDomain.81',
        'D': 'original-edit',
        'E': 'original-unavailable:PHPhotosErrorDomain.3302',
      };
      await scan(problems.keys.toList());
      for (final MapEntry(:key, :value) in problems.entries) {
        await ledger.markHashing(_key(key));
        await ledger.noteWaiting(_key(key), value);
      }

      final rows = (await readAt(at)).waiting;
      final said = {for (final row in rows) row.id: (row.hold, row.detail)};

      expect(said, {
        'A|photo': (PhotosBackupHold.originalOffline, null),
        'B|photo': (PhotosBackupHold.originalPhoneFull, null),
        'C|photo': (
          PhotosBackupHold.originalCloud,
          'Error code: CloudPhotoLibraryErrorDomain.81',
        ),
        'D|photo': (PhotosBackupHold.originalEdit, null),
        'E|photo': (
          PhotosBackupHold.unreadableOriginal,
          'Error code: PHPhotosErrorDomain.3302',
        ),
      });
    });

    test('an item backed up without its edit is counted and named', () async {
      await scan(['A', 'B']);
      for (final (id, originalOnly) in [('A', true), ('B', false)]) {
        await ledger.markHashing(_key(id));
        await ledger.recordHash(
          _key(id),
          blake3: 'a' * 64,
          size: 1,
          originalOnly: originalOnly,
        );
        await ledger.markLinking(_key(id));
        await ledger.markDone(
          _key(id),
          fileId: 'stube:files:file:$id',
          fileName: '$id.jpg',
        );
      }

      final status = await readAt(at);

      expect(status.withoutEditCount, 1);
      expect(status.withoutEdit.single.id, 'A|photo');
      expect(status.waiting, isEmpty);
      expect(status.failed, isEmpty);
    });

    test('Retry failed leaves the pause and every wait as they are', () async {
      await scan(['A', 'B']);
      await fail('B');
      final key = await uploading('A');
      await ledger.deferItem(
        key,
        until,
        ifGeneration: (await ledger.asset(key))!.generation!,
      );
      await ledger.pauseForStorage(
        'dev-1',
        StorageScope.account,
        recheckAt: until,
      );
      final deferred = (await ledger.asset(key))!;
      final device = (await ledger.devices()).single;
      final c = PhotosBackupStatusController(
        ledger: ledger,
        deviceId: 'dev-1',
        now: () => at,
      );
      addTearDown(c.dispose);
      await c.refresh();
      expect(c.status.value!.failedCount, 1);

      await c.retryFailed();

      expect(await ledger.asset(key), deferred);
      expect((await ledger.devices()).single, device);
      final status = c.status.value!;
      expect(status.failedCount, 0);
      expect(status.phase, PhotosBackupPhase.paused);
      expect(status.hold, PhotosBackupHold.storageFullAccount);
      expect(
        status.waiting.firstWhere((w) => w.id == 'A|photo').hold,
        PhotosBackupHold.stillWaiting,
      );
    });

    test(
      'a negative or zero limit lists nothing and counts everything',
      () async {
        await scan(['A', 'B', 'C']);
        await fail('A');

        for (final limit in [-1, -100, 0]) {
          final status = await readAt(at, limit: limit);
          expect(status.failed, isEmpty, reason: '$limit');
          expect(status.waiting, isEmpty, reason: '$limit');
          expect(status.failedCount, 1);
          expect(status.waitingCount, 2);
        }
      },
    );

    test('a huge limit is held to the most the reader lists', () async {
      await ledger.recordScan('dev-1', [
        for (var i = 0; i < photosBackupMaxListRows + 20; i++)
          _scanned('IMG_$i'),
      ]);

      final status = await readAt(at, limit: 1 << 40);

      expect(status.waiting, hasLength(photosBackupMaxListRows));
      expect(status.waitingCount, photosBackupMaxListRows + 20);
    });
  });

  group('the screen on a real ledger', () {
    late PhotosBackupStatusController controller;

    Future<void> show(WidgetTester tester) async {
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: PhotosBackupStatusScreen(
            status: controller.status,
            onRetryFailed: controller.retryFailed,
            onReload: controller.refresh,
            now: () => DateTime(2026, 4, 20, 14, 30),
          ),
        ),
      );
      await tester.pump();
    }

    Future<void> setUpLedger(
      Future<void> Function() fill, {
      DateTime? now,
    }) async {
      await fill();
      controller = PhotosBackupStatusController(
        ledger: ledger,
        deviceId: 'dev-1',
        now: now == null ? DateTime.now : () => now,
      );
      await controller.refresh();
    }

    tearDown(() => controller.dispose());

    testWidgets('never scanned says it does not know', (tester) async {
      await tester.runAsync(() => setUpLedger(() async {}));
      await show(tester);

      expect(
        find.text('Still looking through the photos on this phone'),
        findsOneWidget,
      );
      expect(find.textContaining('up to date'), findsNothing);
    });

    testWidgets('a clean ledger is one quiet line', (tester) async {
      await tester.runAsync(
        () => setUpLedger(() async {
          await scan(['A']);
          await finish('A');
          await completedRun();
        }),
      );
      await show(tester);

      expect(find.text('All photos and videos backed up'), findsOneWidget);
      expect(find.byType(TextButton), findsNothing);
      expect(find.byType(StubeMessageBlock), findsNothing);
    });

    testWidgets('failures show their reasons and Retry failed requeues them', (
      tester,
    ) async {
      await tester.runAsync(
        () => setUpLedger(() async {
          await scan(['A', 'B', 'C']);
          await fail('A');
          await fail('B', problem: 'source-changed');
          await completedRun();
        }),
      );
      await show(tester);

      expect(find.text('2 items couldn’t be backed up'), findsOneWidget);
      expect(find.text('Couldn’t back up · 2'), findsOneWidget);
      expect(
        find.text(
          'Your phone couldn’t read this photo. Check that it opens on your phone, then retry.',
        ),
        findsOneWidget,
      );
      expect(
        find.text('This photo changed while it was being sent.'),
        findsOneWidget,
      );
      expect(find.textContaining('read-failed'), findsNothing);

      await tester.tap(
        find.byKey(const ValueKey('photos-backup-retry-failed')),
      );
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 50)),
      );
      await tester.pump();

      expect(find.textContaining('Couldn’t back up'), findsNothing);
      expect(find.text('3 items not backed up'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('photos-backup-retry-failed')),
        findsNothing,
      );
      expect(find.textContaining('up to date'), findsNothing);
    });

    testWidgets('a refused retry shows an error and the failures stay', (
      tester,
    ) async {
      await tester.runAsync(
        () => setUpLedger(() async {
          await scan(['A']);
          await fail('A');
          await ledger.database.customStatement(
            'CREATE TRIGGER stop BEFORE UPDATE ON asset '
            "BEGIN SELECT RAISE(ABORT, 'refused'); END",
          );
        }),
      );
      await show(tester);

      await tester.tap(
        find.byKey(const ValueKey('photos-backup-retry-failed')),
      );
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 50)),
      );
      await tester.pump();

      expect(
        find.text('Couldn’t retry those items. Try again.'),
        findsOneWidget,
      );
      expect(find.text('Couldn’t back up · 1'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('photos-backup-retry-failed')),
        findsOneWidget,
      );
    });

    testWidgets('a full store shows its words and when it looks again', (
      tester,
    ) async {
      final recheck = DateTime(2026, 4, 20, 20, 30);
      await tester.runAsync(
        () => setUpLedger(() async {
          await scan(['A']);
          await ledger.pauseForStorage(
            'dev-1',
            StorageScope.account,
            recheckAt: recheck.toUtc(),
          );
        }, now: DateTime(2026, 4, 20, 14, 30)),
      );
      await show(tester);

      expect(find.text('Your Stube storage is full'), findsOneWidget);
      expect(find.text('Free up space, then try again.'), findsOneWidget);
      expect(find.text('Next try: today at 8:30 PM'), findsOneWidget);
      expect(find.textContaining('0 of 1 item'), findsOneWidget);
      expect(
        find.textContaining('1 is only on this phone for now'),
        findsOneWidget,
      );
      expect(find.textContaining('up to date'), findsNothing);
    });

    testWidgets('an interrupted scan after a success is not up to date', (
      tester,
    ) async {
      await tester.runAsync(
        () => setUpLedger(() async {
          await scan(['A']);
          await finish('A');
          await completedRun();
          await ledger.startRun(trigger: 'user', at: _t0);
        }),
      );
      await show(tester);

      expect(find.textContaining('up to date'), findsNothing);
      expect(
        find.text('Still looking through the photos on this phone'),
        findsOneWidget,
      );
    });

    testWidgets('a deferred item with no run shows no next try', (
      tester,
    ) async {
      await tester.runAsync(
        () => setUpLedger(() async {
          await scan(['A']);
          final key = _key('A');
          await ledger.markHashing(key);
          await ledger.recordHash(key, blake3: _hash, size: 42);
          await ledger.markUploading(key);
          await ledger.deferItem(
            key,
            DateTime(2026, 4, 20, 14, 50).toUtc(),
            ifGeneration: (await ledger.asset(key))!.generation!,
          );
        }, now: DateTime(2026, 4, 20, 14, 30)),
      );
      await show(tester);

      expect(
        find.text('Still waiting. “Back up now” continues.'),
        findsOneWidget,
      );
      expect(find.textContaining('next try'), findsNothing);
      expect(find.textContaining('by itself'), findsNothing);
    });

    testWidgets('an unreadable ledger says so and offers to read again', (
      tester,
    ) async {
      await tester.runAsync(
        () => setUpLedger(() async {
          await scan(['A']);
        }),
      );
      await tester.runAsync(ledger.close);
      await tester.runAsync(controller.refresh);
      await show(tester);

      expect(
        find.text('Couldn’t read how your backup is doing.'),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('photos-backup-reload')),
        findsOneWidget,
      );
      expect(find.textContaining('up to date'), findsNothing);
    });

    testWidgets('the Not backed up list names the reason of each row', (
      tester,
    ) async {
      await tester.runAsync(
        () => setUpLedger(() async {
          await scan(['A', 'B']);
          await ledger.markHashing(_key('A'));
          await ledger.recordFailure(_key('A'), problem: 'read-failed');
        }),
      );
      await show(tester);

      expect(find.text('2 items not backed up'), findsOneWidget);
      expect(find.text('Had a problem, will be tried again'), findsOneWidget);
      expect(find.text('Press “Back up now” to carry on'), findsOneWidget);
    });
  });
}

/// Counts the writes to the asset table and holds the next one while [hold] is set.
final class _Gate extends QueryInterceptor {
  Completer<void>? hold;
  int updates = 0;

  @override
  Future<int> runUpdate(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) async {
    if (statement.contains('UPDATE "asset"')) {
      updates++;
      await hold?.future;
    }
    return super.runUpdate(executor, statement, args);
  }
}
