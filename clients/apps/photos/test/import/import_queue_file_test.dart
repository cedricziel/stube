// Opening the account's import queue file for the Imports screen (photos-share-import 4.4c): a
// READ-ONLY, existing-only open. It never creates, never writes (no scope pin, no migration, no
// schema), cannot be written through, and fails closed on anything that is not exactly this
// account's queue. Real files in a temp dir, synthetic data.

import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:sqlite3/sqlite3.dart' as sqlite;

import 'queue_file_support.dart';
import 'support.dart' show ada, grace;

/// Everything about the folder: names, sizes and modification times of every entry.
Map<String, (int, DateTime)> snapshot(Directory root) => {
  if (root.existsSync())
    for (final e in root.listSync(recursive: true, followLinks: false))
      e.path: (e is File ? e.lengthSync() : -1, e.statSync().modified),
};

void main() {
  late Directory dir;
  late File file;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('queue-file');
    file = importQueueFileFor(Directory('${dir.path}/durable'));
  });
  tearDown(() => dir.deleteSync(recursive: true));

  test('the file is import/queue.sqlite in the account\'s durable folder', () {
    expect(file.path, endsWith('/durable/import/queue.sqlite'));
  });

  group('absent', () {
    test(
      'no file is null and nothing appears: no file, journal or folder',
      () async {
        expect(await openExistingImportQueue(file, ada), isNull);
        expect(dir.listSync(recursive: true), isEmpty);

        file.parent.parent.createSync(recursive: true);
        expect(await openExistingImportQueue(file, ada), isNull);
        expect(file.parent.existsSync(), isFalse);
        expect(file.parent.parent.listSync(), isEmpty);
      },
    );

    test('a file removed between the look and the open fails closed and '
        'nothing is created', () async {
      await seedQueue(file, ada, batches: [('b1', 'h1')]);

      final q = await openExistingImportQueue(
        file,
        ada,
        afterLook: () async => file.deleteSync(),
      );

      expect(q, isNull);
      expect(file.existsSync(), isFalse);
      expect(file.parent.listSync(), isEmpty);
    });

    test(
      'a file replaced by a folder between the look and the open is refused, '
      'nothing is created',
      () async {
        await seedQueue(file, ada);
        final q = await openExistingImportQueue(
          file,
          ada,
          afterLook: () async {
            file.deleteSync();
            Directory(file.path).createSync();
          },
        ).then<Object?>((v) => v, onError: (Object e) => e);

        expect(q, isA<ImportReadFailed>());
        expect(file.parent.listSync(), hasLength(1));
      },
    );
  });

  group('a valid queue', () {
    test('opens and its rows are readable', () async {
      await seedQueue(file, ada, batches: [('b1', 'h1'), ('b2', 'h1')]);

      final q = await openExistingImportQueue(file, ada);
      addTearDown(() => q?.close());

      expect(q!.scope, ada);
      expect([for (final b in await q.batches()) b.id], ['b1', 'b2']);
      expect(q.epoch, isNonNegative);
      expect(await q.isFenced(), isFalse);
    });

    test('opening, reading and closing changes nothing: bytes, mtime and '
        'the folder\'s listing are identical, and no row is written', () async {
      await seedQueue(file, ada, batches: [('b1', 'h1')]);
      // Let the clock move so a touched file would show a new mtime.
      await Future<void>.delayed(const Duration(milliseconds: 1100));
      final bytes = Uint8List.fromList(file.readAsBytesSync());
      final before = snapshot(dir);

      final q = await openExistingImportQueue(file, ada);
      await q!.batches();
      await q.isFenced();
      await q.close();

      expect(file.readAsBytesSync(), bytes);
      expect(snapshot(dir), before);
      expect(file.parent.listSync().map((e) => e.path.split('/').last), [
        'queue.sqlite',
      ], reason: 'no -journal, -wal or -shm appears');
    });

    test('nothing can be written through the handle', () async {
      await seedQueue(file, ada, batches: [('b1', 'h1')]);
      final q = await openExistingImportQueue(file, ada);
      addTearDown(() => q?.close());

      await expectLater(
        q!.database.customStatement('DELETE FROM import_batch'),
        throwsA(anything),
      );
      await expectLater(
        q.database.customStatement('UPDATE import_scope SET epoch = epoch + 1'),
        throwsA(anything),
      );
      await expectLater(
        q.createBatch(
          id: 'new',
          owner: ada,
          householdId: 'h1',
          createdAt: DateTime.utc(2026),
        ),
        throwsA(anything),
      );
      expect([for (final b in await q.batches()) b.id], ['b1']);
    });
  });

  group('fails closed', () {
    Future<void> refused(Object matcher) async {
      final bytes = file.readAsBytesSync();
      final before = snapshot(dir);
      await expectLater(openExistingImportQueue(file, ada), throwsA(matcher));
      expect(
        file.readAsBytesSync(),
        bytes,
        reason: 'the file is left as it was',
      );
      expect(snapshot(dir).keys, before.keys, reason: 'nothing is created');
    }

    test('another account', () async {
      await seedQueue(file, grace, batches: [('b1', 'h1')]);
      await refused(isA<ImportScopeMismatch>());
    });

    test('another server', () async {
      await seedQueue(
        file,
        const AccountScope(server: 'https://other.example', account: 'ada'),
      );
      await refused(isA<ImportScopeMismatch>());
    });

    test('a file that is not a database', () async {
      file.parent.createSync(recursive: true);
      file.writeAsStringSync('not a database, just some text' * 20);
      await refused(isA<ImportReadFailed>());
    });

    test('an empty database is not turned into a queue', () async {
      file.parent.createSync(recursive: true);
      sqlite.sqlite3.open(file.path).close();
      await refused(isA<ImportReadFailed>());
    });

    test('a database that is not a queue', () async {
      file.parent.createSync(recursive: true);
      sqlite.sqlite3.open(file.path)
        ..execute('PRAGMA user_version = 1')
        ..execute('CREATE TABLE something_else (id INTEGER)')
        ..close();
      await refused(isA<ImportReadFailed>());
    });

    test('a queue whose scope was never pinned (no scope row)', () async {
      await seedQueue(file, ada);
      sqlite.sqlite3.open(file.path)
        ..execute('DELETE FROM import_scope')
        ..close();
      await refused(isA<ImportReadFailed>());
    });

    test('a queue with an extra table', () async {
      await seedQueue(file, ada);
      sqlite.sqlite3.open(file.path)
        ..execute('CREATE TABLE extra (id INTEGER)')
        ..close();
      await refused(isA<ImportReadFailed>());
    });

    test('a queue with a missing table', () async {
      await seedQueue(file, ada);
      sqlite.sqlite3.open(file.path)
        ..execute('DROP TABLE landing_folder')
        ..close();
      await refused(isA<ImportReadFailed>());
    });

    test('a queue with an altered column set', () async {
      await seedQueue(file, ada);
      sqlite.sqlite3.open(file.path)
        ..execute('ALTER TABLE import_batch ADD COLUMN surprise TEXT')
        ..close();
      await refused(isA<ImportReadFailed>());
    });

    test('a queue written by a newer build', () async {
      await seedQueue(file, ada);
      sqlite.sqlite3.open(file.path)
        ..execute('PRAGMA user_version = 99')
        ..close();
      await refused(isA<ImportSchemaTooNew>());
    });

    test('a queue of an older schema is not migrated', () async {
      await seedQueue(file, ada);
      sqlite.sqlite3.open(file.path)
        ..execute('PRAGMA user_version = 0')
        ..close();
      await refused(isA<ImportReadFailed>());
    });

    test('an account that is signing out', () async {
      await seedQueue(file, ada, batches: [('b1', 'h1')]);
      sqlite.sqlite3.open(file.path)
        ..execute('UPDATE import_scope SET signing_out = 1')
        ..close();
      await refused(isA<ImportAccountClosing>());
    });

    test('a link, even to a real queue, is never followed', () async {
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

    test('a folder in its place', () async {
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
  });

  // A read-only open of a WAL-mode database can still create its -wal and -shm files, so the
  // header is looked at first: bytes 18 and 19 (the file format's write and read version) say
  // 2 for WAL, and either one refuses the file before SQLite is asked to open it.
  group('a database in WAL mode is refused before SQLite opens it', () {
    // Everything about the folder: names, sizes, times and the bytes of every file.
    Map<String, (int, DateTime, List<int>)> full(Directory root) => {
      for (final e in root.listSync(recursive: true, followLinks: false))
        e.path: (
          e is File ? e.lengthSync() : -1,
          e.statSync().modified,
          e is File ? e.readAsBytesSync() : const <int>[],
        ),
    };

    List<String> names(Directory root) =>
        [for (final e in root.listSync(recursive: true)) e.path.split('/').last]
          ..sort();

    Future<void> refusedUntouched() async {
      // Let the clock move so a touched file would show a new mtime.
      await Future<void>.delayed(const Duration(milliseconds: 1100));
      final before = full(dir);
      await expectLater(
        openExistingImportQueue(file, ada),
        throwsA(isA<ImportReadFailed>()),
      );
      final after = full(dir);
      expect(after.keys, before.keys, reason: 'nothing was created');
      for (final path in before.keys) {
        expect(after[path]!.$1, before[path]!.$1, reason: 'size of $path');
        expect(after[path]!.$2, before[path]!.$2, reason: 'mtime of $path');
        expect(after[path]!.$3, before[path]!.$3, reason: 'bytes of $path');
      }
      expect(names(dir).where((n) => n.endsWith('-wal')), isEmpty);
      expect(names(dir).where((n) => n.endsWith('-shm')), isEmpty);
    }

    void patch(int offset, int value) {
      final raf = file.openSync(mode: FileMode.append);
      raf
        ..setPositionSync(offset)
        ..writeByteSync(value)
        ..closeSync();
    }

    test('a rollback-journal queue is the control: both header bytes say 1 '
        'and it opens and lists its rows', () async {
      await seedQueue(file, ada, batches: [('b1', 'h1')]);
      final header = file.readAsBytesSync().sublist(0, 100);
      expect([header[18], header[19]], [1, 1]);

      final q = await openExistingImportQueue(file, ada);
      addTearDown(() => q?.close());
      expect([for (final b in await q!.batches()) b.id], ['b1']);
    });

    test('a real checkpointed WAL queue with no sidecars is refused and the '
        'folder is identical before and after', () async {
      await seedQueue(file, ada, batches: [('b1', 'h1')]);
      // Made WAL through a normal handle, checkpointed and closed: no -wal or -shm remains.
      final raw = sqlite.sqlite3.open(file.path);
      raw
        ..execute('PRAGMA journal_mode = WAL')
        ..execute('PRAGMA wal_checkpoint(TRUNCATE)')
        ..close();
      final header = file.readAsBytesSync().sublist(0, 100);
      expect([header[18], header[19]], [2, 2], reason: 'it really is WAL');
      expect(names(dir).where((n) => n.endsWith('-wal')), isEmpty);
      expect(names(dir).where((n) => n.endsWith('-shm')), isEmpty);

      await refusedUntouched();
    });

    test('byte 18 alone saying 2 is refused', () async {
      await seedQueue(file, ada, batches: [('b1', 'h1')]);
      patch(18, 2);
      expect(file.readAsBytesSync()[19], 1);
      await refusedUntouched();
    });

    test('byte 19 alone saying 2 is refused', () async {
      await seedQueue(file, ada, batches: [('b1', 'h1')]);
      patch(19, 2);
      expect(file.readAsBytesSync()[18], 1);
      await refusedUntouched();
    });

    test('a file shorter than a header is refused', () async {
      file.parent.createSync(recursive: true);
      file.writeAsBytesSync(Uint8List(99));
      await refusedUntouched();

      file.writeAsBytesSync(Uint8List(0));
      await refusedUntouched();
    });

    test(
      'a header that cannot be read is refused, not treated as absent',
      () async {
        await seedQueue(file, ada, batches: [('b1', 'h1')]);
        final before = names(dir);
        Process.runSync('chmod', ['000', file.path]);
        addTearDown(() => Process.runSync('chmod', ['600', file.path]));
        await expectLater(
          openExistingImportQueue(file, ada),
          throwsA(isA<ImportReadFailed>()),
        );
        expect(names(dir), before, reason: 'nothing was created');
      },
    );

    test('the refusal carries a code and no path', () async {
      await seedQueue(file, ada);
      patch(18, 2);
      try {
        await openExistingImportQueue(file, ada);
        fail('should have been refused');
      } on ImportQueueException catch (e) {
        expect('$e', isNot(contains(dir.path)));
        expect('$e', isNot(contains('queue.sqlite')));
      }
    });
  });
}
