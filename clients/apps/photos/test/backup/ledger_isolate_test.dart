// The ledger's SQLite work runs on an isolate of its own, never on the caller's, which in the app
// is the UI isolate. That isolate ends with the ledger, or with the isolate that opened it.

import 'dart:async';
import 'dart:io';
import 'dart:isolate';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/ledger_file.dart';

import '../support/backup_world.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
final _t0 = DateTime.utc(2026, 3, 1, 10);

/// One SQLite call that takes hundreds of milliseconds.
const _slowQuery =
    'WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c '
    'WHERE x < 3000000) SELECT count(*) AS n FROM c';

/// How often a timer of this isolate fires while SQLite runs [_slowQuery] for [ledger].
Future<int> _ticksDuring(BackupLedger ledger) async {
  var ticks = 0;
  final timer = Timer.periodic(const Duration(milliseconds: 1), (_) => ticks++);
  await ledger.database.customSelect(_slowQuery).get();
  timer.cancel();
  return ticks;
}

/// Opens the ledger, leaves a write transaction open and waits to be killed.
Future<void> _holdTransaction((String, SendPort) message) async {
  final (path, ready) = message;
  final ledger = await openExistingBackupLedger(File(path), _scope);
  await ledger.database.transaction(() async {
    await ledger.database.customStatement(
      'INSERT INTO run (id, started_at) VALUES (999, 0)',
    );
    ready.send(null);
    await Completer<void>().future;
  });
}

/// The files of this process still open on a path under [folder].
Future<List<String>> _openUnder(Directory folder) async {
  final open = <String>[];
  await for (final fd in Directory('/proc/self/fd').list(followLinks: false)) {
    try {
      final target = await Link(fd.path).target();
      if (target.startsWith(folder.path)) open.add(target);
    } on FileSystemException {
      // Closed while listing.
    }
  }
  return open;
}

void main() {
  late Directory folder;
  late File file;

  setUp(() async {
    driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
    folder = await Directory.systemTemp.createTemp('ledger-isolate');
    folder = Directory(await folder.resolveSymbolicLinks());
    file = File('${folder.path}/ledger.sqlite');
  });

  tearDown(() => folder.delete(recursive: true));

  test('a_new_ledger_runs_sqlite_off_the_callers_isolate', () async {
    final ledger = await createBackupLedger(file, _scope);
    addTearDown(ledger.close);

    expect(await _ticksDuring(ledger), greaterThan(0));
  });

  test('an_existing_ledger_runs_sqlite_off_the_callers_isolate', () async {
    await (await createBackupLedger(file, _scope)).close();
    final ledger = await openExistingBackupLedger(file, _scope);
    addTearDown(ledger.close);

    expect(await _ticksDuring(ledger), greaterThan(0));
  });

  test('a_closed_ledger_holds_no_file_open', () async {
    final ledger = await createBackupLedger(file, _scope);
    await ledger.startRun(trigger: 'explicit', at: _t0);

    await ledger.close();
    await ledger.close();

    expect(await _openUnder(folder), isEmpty);
  }, skip: Platform.isLinux ? null : 'reads /proc/self/fd');

  test('a_refused_open_holds_no_file_open', () async {
    await (await createBackupLedger(file, _scope)).close();
    final other = await createBackupLedger(file, _scope);
    await other.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'Phone',
      createdAt: _t0,
    );
    await other.close();

    await expectLater(
      openExistingBackupLedger(
        file,
        const AccountScope(server: 'https://home.example', account: 'bob'),
      ),
      throwsA(isA<LedgerScopeMismatch>()),
    );

    expect(await _openUnder(folder), isEmpty);
  }, skip: Platform.isLinux ? null : 'reads /proc/self/fd');

  // Sign-out and an account switch both end the account's backup with `close`.
  test('closing_a_backup_mid_run_frees_the_accounts_ledger', () async {
    final world = await BackupWorld.create(claimed: false);
    addTearDown(world.close);
    final backup = world.makeBackup();
    await world.register(backup);
    final hold = world.source.hold = Completer<void>();
    final reached = world.source.reached = Completer<void>();
    await backup.backUpNow();
    await reached.future;

    final closing = backup.close();
    hold.complete();
    await closing;

    final account = Directory(await world.dir.resolveSymbolicLinks());
    expect(await _openUnder(account), isEmpty);
  }, skip: Platform.isLinux ? null : 'reads /proc/self/fd');

  test('a_killed_opener_leaves_no_lock', () async {
    await (await createBackupLedger(file, _scope)).close();
    final ready = ReceivePort();
    final gone = ReceivePort();
    final opener = await Isolate.spawn(_holdTransaction, (
      file.path,
      ready.sendPort,
    ), onExit: gone.sendPort);
    await ready.first;

    opener.kill(priority: Isolate.immediate);
    await gone.first;

    final ledger = await openExistingBackupLedger(file, _scope);
    addTearDown(ledger.close);
    await ledger.startRun(trigger: 'explicit', at: _t0);
    expect(await ledger.run(999), isNull);
  });
}
