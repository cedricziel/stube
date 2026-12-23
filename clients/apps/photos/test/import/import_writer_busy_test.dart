// The writing import database waits a moment for a reader instead of failing
// (design A18): a rollback-journal SQLite refuses a commit while another
// connection (the queue screen, a sign-out pass) is reading, unless the
// connection waits for it.

import 'dart:io';
import 'dart:isolate';

import 'package:drift/drift.dart'
    show OpeningDetails, QueryExecutor, QueryExecutorUser;
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:sqlite3/sqlite3.dart' as sql;

import 'support.dart';

/// Reads the file in another isolate and keeps the read open for [hold]. The
/// returned future completes when the read is open; [done] when it is over.
Future<(Future<void> opened, Future<void> done)> readFor(
  String path,
  Duration hold,
) async {
  final port = ReceivePort();
  final events = port.asBroadcastStream();
  final opened = events.firstWhere((m) => m == 'open');
  final done = events.firstWhere((m) => m == 'closed');
  await Isolate.spawn((List<Object> a) {
    final send = a[0] as SendPort;
    final db = sql.sqlite3.open(a[1] as String);
    db.execute('BEGIN');
    db.select('SELECT count(*) FROM sqlite_master');
    send.send('open');
    sleep(Duration(milliseconds: a[2] as int));
    db.execute('COMMIT');
    db.close();
    send.send('closed');
  }, [port.sendPort, path, hold.inMilliseconds]);
  return (opened.then<void>((_) {}), done.then<void>((_) {}));
}

/// Opens an executor and nothing else, to read a pragma from its connection.
final class _Opener extends QueryExecutorUser {
  @override
  int get schemaVersion => 1;

  @override
  Future<void> beforeOpen(
    QueryExecutor executor,
    OpeningDetails details,
  ) async {}
}

void main() {
  test('the_writing_connection_waits_500_ms_for_a_lock_by_default', () async {
    final dir = Directory.systemTemp.createTempSync('stube-writer-busy-');
    addTearDown(() => dir.deleteSync(recursive: true));
    final executor = openImportWriterDatabase(File('${dir.path}/queue.sqlite'));
    addTearDown(executor.close);
    await executor.ensureOpen(_Opener());

    final rows = await executor.runSelect('PRAGMA busy_timeout', const []);

    expect(rows.single.values.single, importWriterBusyTimeoutMs);
    expect(importWriterBusyTimeoutMs, 500);
  });

  // The wait is long here so that the test does not depend on the clock: a runner that starts the
  // reader's commit late still finds the writer waiting. The default is proved by the test above.
  test('a_write_waits_for_a_reader_instead_of_failing', () async {
    final dir = Directory.systemTemp.createTempSync('stube-writer-busy-');
    addTearDown(() => dir.deleteSync(recursive: true));
    final file = File('${dir.path}/queue.sqlite');
    final queue = await ImportQueue.open(
      openImportWriterDatabase(file, busyTimeoutMs: 30000),
      ada,
    );
    addTearDown(queue.close);
    final (opened, done) = await readFor(
      file.path,
      const Duration(milliseconds: 300),
    );
    await opened;

    await queue.createBatch(
      id: 'b1',
      owner: ada,
      householdId: 'h1',
      createdAt: DateTime.utc(2026),
    );

    expect([for (final b in await queue.batches()) b.id], ['b1']);
    await done;
  });
}
