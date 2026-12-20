// Opening the account's import queue file for the Imports screen (photos-share-import 4.4c): it
// opens one that exists and never makes one, refuses what is not a queue of this account before
// it is touched, and says nothing but codes.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:sqlite3/sqlite3.dart' as sqlite;

import 'queue_file_support.dart';
import 'support.dart' show ada, grace;

void main() {
  late Directory dir;
  late File file;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('queue-file');
    file = importQueueFileFor(Directory('${dir.path}/durable'));
  });
  tearDown(() => dir.deleteSync(recursive: true));

  test('the file sits in the account\'s durable folder', () {
    expect(file.path, endsWith('/durable/import-queue.sqlite'));
  });

  test(
    'no file is null, and nothing appears: no file, journal or folder',
    () async {
      expect(await openExistingImportQueue(file, ada), isNull);
      expect(dir.listSync(recursive: true), isEmpty);

      file.parent.createSync();
      expect(await openExistingImportQueue(file, ada), isNull);
      expect(file.parent.listSync(), isEmpty);
    },
  );

  test('a queue of this account opens and lists its batches', () async {
    await seedQueue(file, ada, batches: [('b1', 'h1'), ('b2', 'h1')]);

    final q = await openExistingImportQueue(file, ada);
    addTearDown(() => q?.close());

    expect(q!.scope, ada);
    expect([for (final b in await q.batches()) b.id], ['b1', 'b2']);
  });

  Future<void> refused(Object matcher, {File? target}) async {
    final f = target ?? file;
    final before = f.readAsBytesSync();
    await expectLater(openExistingImportQueue(f, ada), throwsA(matcher));
    expect(f.readAsBytesSync(), before, reason: 'the file is left as it was');
    expect(f.parent.listSync().length, 1, reason: 'no journal is left');
  }

  test('a queue of another account is refused, untouched', () async {
    await seedQueue(file, grace, batches: [('b1', 'h1')]);

    await refused(isA<ImportScopeMismatch>());
  });

  test('a file that is not a database is refused, untouched', () async {
    file.parent.createSync(recursive: true);
    file.writeAsStringSync('not a database, just some text' * 20);

    await refused(isA<ImportReadFailed>());
  });

  test('a database that is not a queue is refused, untouched', () async {
    file.parent.createSync(recursive: true);
    final raw = sqlite.sqlite3.open(file.path)
      ..execute('PRAGMA user_version = 1')
      ..execute('CREATE TABLE something_else (id INTEGER)');
    raw.close();

    await refused(isA<ImportReadFailed>());
  });

  test('a database with a scope table but no queue schema is refused', () async {
    file.parent.createSync(recursive: true);
    final raw = sqlite.sqlite3.open(file.path)
      ..execute(
        'CREATE TABLE import_scope (id INTEGER, server TEXT, account TEXT)',
      )
      ..execute(
        "INSERT INTO import_scope VALUES (1, '${ada.server}', '${ada.account}')",
      );
    raw.close();

    await refused(isA<ImportReadFailed>());
  });

  test('a queue whose scope was never pinned is refused', () async {
    await seedQueue(file, ada);
    final raw = sqlite.sqlite3.open(file.path)
      ..execute('DELETE FROM import_scope');
    raw.close();

    await refused(isA<ImportReadFailed>());
  });

  test('an empty database is refused and not turned into a queue', () async {
    file.parent.createSync(recursive: true);
    sqlite.sqlite3.open(file.path).close();

    await refused(isA<ImportReadFailed>());
  });

  test('a queue written by a newer build is refused, untouched', () async {
    await seedQueue(file, ada, batches: [('b1', 'h1')]);
    final raw = sqlite.sqlite3.open(file.path)
      ..execute('PRAGMA user_version = 99');
    raw.close();

    await refused(isA<ImportSchemaTooNew>());
  });

  test('a link is never followed, even to a real queue', () async {
    final real = File('${dir.path}/real.sqlite');
    await seedQueue(real, ada, batches: [('b1', 'h1')]);
    file.parent.createSync(recursive: true);
    Link(file.path).createSync(real.path);
    final before = real.readAsBytesSync();

    await expectLater(
      openExistingImportQueue(file, ada),
      throwsA(isA<ImportReadFailed>()),
    );

    expect(real.readAsBytesSync(), before);
  });

  test('a folder in its place is refused', () async {
    Directory(file.path).createSync(recursive: true);

    await expectLater(
      openExistingImportQueue(file, ada),
      throwsA(isA<ImportReadFailed>()),
    );
  });

  test('a refusal carries a code and no path', () async {
    file.parent.createSync(recursive: true);
    file.writeAsStringSync('x' * 200);
    try {
      await openExistingImportQueue(file, ada);
      fail('should have been refused');
    } on ImportQueueException catch (e) {
      expect('$e', isNot(contains(dir.path)));
    }
  });

  test('opening an existing queue changes none of its rows', () async {
    await seedQueue(file, ada, batches: [('b1', 'h1')]);
    List<Object?> rows() {
      final raw = sqlite.sqlite3.open(
        file.path,
        mode: sqlite.OpenMode.readOnly,
      );
      try {
        return [
          raw.select('SELECT * FROM import_batch').toString(),
          raw.select('SELECT * FROM import_item').toString(),
          raw.select('SELECT * FROM import_scope').toString(),
        ];
      } finally {
        raw.close();
      }
    }

    final before = rows();
    final q = await openExistingImportQueue(file, ada);
    await q!.batches();
    await q.close();

    expect(rows(), before);
  });
}
