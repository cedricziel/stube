import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _key = AssetKey(deviceId: 'dev-1', localId: 'IMG_1', resource: 'photo');
final _t0 = DateTime.utc(2026, 3, 1, 10);
final _t1 = DateTime.utc(2026, 3, 2, 10);
const _hash =
    'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262';

ScannedResource _scanned(DateTime modifiedAt, {String localId = 'IMG_1'}) =>
    ScannedResource(
      localId: localId,
      resource: 'photo',
      modifiedAt: modifiedAt,
      takenAt: DateTime.utc(2026, 2, 28),
    );

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupLedger ledger;

  setUp(() async {
    ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'iPhone',
      createdAt: _t0,
    );
  });
  tearDown(() => ledger.close());

  Future<void> toDone() async {
    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: _hash, size: 42);
    await ledger.markUploading(_key);
    await ledger.markLinking(_key);
    await ledger.markDone(
      _key,
      fileId: 'stube:files:file:1',
      fileName: 'IMG_1.HEIC',
    );
  }

  test('new_or_modified_asset_becomes_pending', () async {
    final first = await ledger.recordScan('dev-1', [
      _scanned(_t0),
      _scanned(_t0, localId: 'IMG_2'),
    ]);
    expect((first.added, first.changed, first.unchanged), (2, 0, 0));
    final row = (await ledger.asset(_key))!;
    expect(row.status, 'pending');
    expect(row.modifiedAt, _t0.millisecondsSinceEpoch);
    expect(row.takenAt, DateTime.utc(2026, 2, 28).millisecondsSinceEpoch);

    await toDone();
    final second = await ledger.recordScan('dev-1', [_scanned(_t1)]);
    expect((second.added, second.changed, second.unchanged), (0, 1, 0));
    final edited = (await ledger.asset(_key))!;
    expect(edited.status, 'pending');
    expect(edited.modifiedAt, _t1.millisecondsSinceEpoch);
  });

  test('unchanged_done_asset_is_not_touched', () async {
    await ledger.recordScan('dev-1', [_scanned(_t0)]);
    await toDone();
    await ledger.database.customStatement('CREATE TABLE touched (n INTEGER)');
    await ledger.database.customStatement(
      'CREATE TRIGGER log_update AFTER UPDATE ON asset '
      'BEGIN INSERT INTO touched VALUES (1); END',
    );
    final before = await ledger.asset(_key);

    final summary = await ledger.recordScan('dev-1', [_scanned(_t0)]);

    expect((summary.added, summary.changed, summary.unchanged), (0, 0, 1));
    expect(await ledger.asset(_key), before);
    final writes = await ledger.database
        .customSelect('SELECT count(*) AS n FROM touched')
        .getSingle();
    expect(writes.data['n'], 0);
  });

  test('transitions_count_attempts_and_keep_a_problem_code', () async {
    await ledger.recordScan('dev-1', [_scanned(_t0)]);
    await expectLater(
      ledger.markDone(_key, fileId: 'f', fileName: 'n'),
      throwsA(isA<LedgerInvalidTransition>()),
    );
    await expectLater(
      ledger.markUploading(_key),
      throwsA(isA<LedgerInvalidTransition>()),
    );

    for (final attempt in [1, 2]) {
      await ledger.markHashing(_key);
      await ledger.recordFailure(_key, problem: 'read-failed');
      final row = (await ledger.asset(_key))!;
      expect(
        (row.status, row.attempts, row.lastProblem),
        ('pending', attempt, 'read-failed'),
      );
    }
    await ledger.markHashing(_key);
    await ledger.recordFailure(_key, problem: 'digest-mismatch');
    final failed = (await ledger.asset(_key))!;
    expect(
      (failed.status, failed.attempts, failed.lastProblem),
      ('failed', 3, 'digest-mismatch'),
    );

    // Raw error text is not a problem code and changes nothing.
    await expectLater(
      ledger.recordFailure(_key, problem: 'SocketException: /var/mobile/x'),
      throwsArgumentError,
    );
    expect((await ledger.asset(_key))!.attempts, 3);

    await ledger.recordScan('dev-1', [_scanned(_t1)]);
    await toDone();
    final done = (await ledger.asset(_key))!;
    expect(
      (done.status, done.lastProblem, done.blake3, done.size),
      ('done', null, _hash, 42),
    );

    await ledger.recordScan('dev-1', [_scanned(_t0, localId: 'IMG_3')]);
    const skipped = AssetKey(
      deviceId: 'dev-1',
      localId: 'IMG_3',
      resource: 'photo',
    );
    await ledger.markSkipped(skipped, problem: 'excluded-by-policy');
    final row = (await ledger.asset(skipped))!;
    expect((row.status, row.lastProblem), ('skipped', 'excluded-by-policy'));
  });

  test('run_records_counts_and_stop_reason', () async {
    final id = await ledger.startRun(trigger: 'user', at: _t0);
    var run = (await ledger.run(id))!;
    expect(
      (run.startedAt, run.endedAt, run.trigger),
      (_t0.millisecondsSinceEpoch, null, 'user'),
    );

    await ledger.endRun(
      id,
      at: _t1,
      uploaded: 5,
      skipped: 2,
      failed: 1,
      bytes: 9000,
      stopReason: 'battery-saver',
    );
    run = (await ledger.run(id))!;
    expect(
      (
        run.endedAt,
        run.uploaded,
        run.skipped,
        run.failed,
        run.bytes,
        run.stopReason,
      ),
      (_t1.millisecondsSinceEpoch, 5, 2, 1, 9000, 'battery-saver'),
    );
    await expectLater(
      ledger.endRun(id, at: _t1, uploaded: 0, skipped: 0, failed: 0, bytes: 0),
      throwsStateError,
    );
    expect((await ledger.run(id))!.uploaded, 5);
  });

  test('the_upload_queue_is_the_uploaders_rows_newest_first', () async {
    Future<void> stage(String id, DateTime taken, {DateTime? modified}) async {
      final k = AssetKey(deviceId: 'dev-1', localId: id, resource: 'photo');
      await ledger.recordScan('dev-1', [
        ScannedResource(
          localId: id,
          resource: 'photo',
          modifiedAt: modified ?? _t0,
          takenAt: taken,
        ),
      ]);
      await ledger.markHashing(k);
      await ledger.recordHash(k, blake3: _hash, size: 1);
      await ledger.markUploading(k);
    }

    await stage('old', DateTime.utc(2020));
    await stage('new', DateTime.utc(2026, 3));
    await stage('mid', DateTime.utc(2024), modified: DateTime.utc(2027));
    await ledger.recordScan('dev-1', [_scanned(_t0, localId: 'pending')]);
    await ledger.markLinking(
      const AssetKey(deviceId: 'dev-1', localId: 'mid', resource: 'photo'),
    );

    final queue = await ledger.uploadQueue('dev-1');

    expect([for (final r in queue) r.localId], ['new', 'mid', 'old']);
    expect(await ledger.uploadQueue('dev-2'), isEmpty);
  });

  test('scan_for_an_unknown_device_fails', () async {
    await expectLater(
      ledger.recordScan('dev-9', [_scanned(_t0)]),
      throwsA(isA<LedgerUnknownDevice>()),
    );
  });
}
