// A ledger write or read that meets another connection's lock waits for it instead of ending the
// run. The other connection may be one of this isolate's own (the status being read), which can
// only go on once the waiting write yields.

import 'dart:async';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_status_reader.dart';
import 'package:photos/backup/ledger_file.dart';
import 'package:sqlite3/sqlite3.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
final _t0 = DateTime.utc(2026, 3, 1, 10);

void main() {
  late Directory folder;
  late File file;
  late BackupLedger ledger;
  late Database other;

  Future<void> register() => ledger.registerDevice(
    id: 'dev-1',
    owner: _scope,
    household: 'h1',
    name: 'Phone',
    createdAt: _t0,
  );

  /// Holds a read of the other connection, which a commit has to wait for.
  void holdRead() => other
    ..execute('BEGIN')
    ..select('SELECT count(*) FROM run');

  setUp(() async {
    driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
    folder = await Directory.systemTemp.createTemp('ledger-contention');
    file = File('${folder.path}/ledger.sqlite');
    await (await createBackupLedger(file, _scope)).close();
    ledger = await openExistingBackupLedger(file, _scope);
    other = sqlite3.open(file.path);
  });

  tearDown(() async {
    other.close();
    await ledger.close();
    await folder.delete(recursive: true);
  });

  /// Ends the other connection's transaction later, on this isolate.
  void releaseAfter(Duration held) =>
      Timer(held, () => other.execute('COMMIT'));

  test('a_run_starts_although_the_status_is_being_read', () async {
    holdRead();
    releaseAfter(const Duration(milliseconds: 300));

    final id = await ledger.startRun(trigger: 'explicit', at: _t0);

    expect((await ledger.run(id))?.startedAt, _t0.millisecondsSinceEpoch);
    expect(await ledger.run(id + 1), isNull, reason: 'begun once');
  });

  test('a_transaction_that_cannot_commit_is_done_again_as_a_whole', () async {
    await register();
    holdRead();
    releaseAfter(const Duration(milliseconds: 300));

    final summary = await ledger.recordScan('dev-1', [
      for (var i = 0; i < 3; i++)
        ScannedResource(localId: 'IMG_$i', resource: 'photo', modifiedAt: _t0),
    ]);

    expect((summary.added, summary.unchanged), (3, 0));
    expect((await ledger.unfinishedRows('dev-1')).length, 3);
  });

  test('a_write_that_never_gets_the_lock_fails_and_writes_nothing', () async {
    holdRead();

    await expectLater(register(), throwsA(isA<LedgerWriteFailed>()));

    other.execute('COMMIT');
    expect(await ledger.devices(), isEmpty);
  });

  test('a_read_waits_for_a_writer_to_commit', () async {
    other.execute('BEGIN EXCLUSIVE');
    releaseAfter(const Duration(milliseconds: 300));

    expect(await ledger.devices(), isEmpty);
  });

  test('the_status_waits_for_a_writer_to_commit', () async {
    await register();
    other.execute('BEGIN EXCLUSIVE');
    releaseAfter(const Duration(milliseconds: 300));

    final status = await ledger.readStatus(
      'dev-1',
      listLimit: 10,
      includeVideos: true,
    );

    expect(status.total, 0);
  });

  test('a_new_ledger_waits_for_a_lock_like_an_existing_one', () async {
    final made = await createBackupLedger(
      File('${folder.path}/new.sqlite'),
      _scope,
    );

    final row = await made.database
        .customSelect('PRAGMA busy_timeout')
        .getSingle();

    expect(row.data.values.single, ledgerBusyTimeoutMs);
    await made.close();
  });
}
