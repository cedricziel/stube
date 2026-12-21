import 'dart:async';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:photos/import/import_queue_holder.dart';
import 'package:photos/import/import_sign_out.dart';
import 'package:photos/import/import_sign_out_intent.dart';
import 'package:photos/import/import_sign_out_queue.dart';
import 'package:photos/import/staging_area.dart';
import 'package:sqlite3/sqlite3.dart' show OpenMode, sqlite3;

import 'staging_support.dart' as staging;

// The durable sign-out of one account's import over a REAL queue file and REAL staged bytes in a
// temp folder (synthetic): fences a queue this process never opened, deletes only the file's
// generation of this account's staging, never makes a queue, and says what is owed.
void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  const scope = AccountScope(server: 'https://photos.example', account: 'ada');
  const otherAccount = AccountScope(
    server: 'https://photos.example',
    account: 'bea',
  );
  const otherServer = AccountScope(
    server: 'https://away.example',
    account: 'ada',
  );

  late Directory root;
  late Directory durable;
  late Directory other;
  late staging.World world;

  setUp(() {
    root = Directory.systemTemp.createTempSync('signout-');
    durable = Directory('${root.path}/ada')..createSync();
    other = Directory('${root.path}/bea')..createSync();
    world = staging.World();
  });

  tearDown(() async {
    // A test may leave a directory it made unremovable.
    await Process.run('chmod', ['-R', '755', root.path]);
    root.deleteSync(recursive: true);
    world.dispose();
  });

  File fileOf(Directory d) => importQueueFileFor(d);

  StagingArea areaOf(Directory d, AccountScope s, int epoch) => StagingArea(
    root: Directory('${d.path}/import/staging'),
    scope: s,
    epoch: epoch,
    freeSpace: () async => 1 << 40,
  );

  /// Makes the queue file of [d] for [s] with one confirmed batch and its staged bytes, as the
  /// import would have, then closes it: the file is written by "another instance".
  Future<int> seed(Directory d, AccountScope s, {String id = 'b1'}) async {
    fileOf(d).parent.createSync(recursive: true);
    final q = await ImportQueue.open(NativeDatabase(fileOf(d)), s);
    final t = DateTime.utc(2026, 1, 1);
    await q.createBatch(
      id: id,
      owner: s,
      householdId: 'h1',
      createdAt: t,
      confirmedAt: t,
    );
    await q.addItem(
      id: '$id-i',
      batchId: id,
      part: 'single',
      stagedName: '$id-file',
      displayName: '$id.jpg',
      mediaType: 'image/jpeg',
      size: 10,
    );
    final epoch = q.epoch;
    await q.close();
    await staging.stage(areaOf(d, s, epoch), id, ['$id-file']);
    return epoch;
  }

  List<String> files(Directory d) => [
    if (d.existsSync())
      for (final e in d.listSync(recursive: true, followLinks: false))
        if (e is File) e.path,
  ]..sort();

  List<String> everything(Directory d) => [
    if (d.existsSync())
      for (final e in d.listSync(recursive: true, followLinks: false)) e.path,
  ]..sort();

  ImportSignOut signOutOf(Directory d, AccountScope s) =>
      ImportSignOut(durable: d, scope: s);

  Future<ImportQueue> open(Directory d, AccountScope s) =>
      ImportQueue.open(NativeDatabase(fileOf(d)), s);

  group('fencing the queue file', () {
    test('a_queue_this_process_never_opened_is_fenced_and_emptied', () async {
      final epoch = await seed(durable, scope);
      expect(files(Directory('${durable.path}/import/staging')), hasLength(3));

      final result = await signOutOf(durable, scope).run();

      expect(result.state, ImportSignOutState.clean);
      expect(result.report!.batchesCleared, 1);
      // Nothing of the generation is left on disk: bytes, manifest, lease.
      expect(files(Directory('${durable.path}/import/staging')), isEmpty);
      // A later open sees a queue on the next generation with no work in it.
      final later = await open(durable, scope);
      expect(later.epoch, epoch + 1);
      expect(await later.batches(), isEmpty);
      await later.close();
    });

    test('a_handle_the_app_holds_open_is_fenced_by_the_file', () async {
      await seed(durable, scope);
      final held = await open(durable, scope);
      expect(await held.isFenced(), isFalse);

      await signOutOf(durable, scope).run();

      // The old generation's handle can make no new work, with no help from the app.
      expect(await held.isFenced(), isTrue);
      await expectLater(
        held.createBatch(
          id: 'late',
          owner: scope,
          householdId: 'h1',
          createdAt: DateTime.utc(2026, 1, 2),
        ),
        throwsA(isA<ImportAccountClosing>()),
      );
      await held.close();
    });

    test('an_absent_queue_is_not_created_and_nothing_appears', () async {
      final before = everything(root);

      final result = await signOutOf(durable, scope).run();

      expect(result.state, ImportSignOutState.absent);
      expect(everything(root), before);
      expect(fileOf(durable).existsSync(), isFalse);
      expect(fileOf(durable).parent.existsSync(), isFalse);
    });

    test('a_file_with_no_schema_is_left_exactly_as_it_was', () async {
      fileOf(durable).parent.createSync(recursive: true);
      fileOf(durable).writeAsBytesSync(const []);

      final result = await signOutOf(durable, scope).run();

      expect(result.state, ImportSignOutState.absent);
      expect(fileOf(durable).lengthSync(), 0);
      expect(
        everything(durable),
        [fileOf(durable).parent.path, fileOf(durable).path]..sort(),
      );
    });

    test('another_accounts_queue_is_refused_and_untouched', () async {
      await seed(durable, otherAccount);
      final bytes = fileOf(durable).readAsBytesSync();
      final staged = files(Directory('${durable.path}/import/staging'));

      final result = await signOutOf(durable, scope).run();

      expect(result.state, ImportSignOutState.unreadable);
      expect(result.isOwed, isTrue);
      expect(fileOf(durable).readAsBytesSync(), bytes);
      expect(files(Directory('${durable.path}/import/staging')), staged);
    });

    test('a_newer_schema_is_refused_and_untouched', () async {
      await seed(durable, scope);
      sqlite3.open(fileOf(durable).path)
        ..execute('PRAGMA user_version = 99')
        ..close();
      final bytes = fileOf(durable).readAsBytesSync();

      final result = await signOutOf(durable, scope).run();

      expect(result.state, ImportSignOutState.unreadable);
      expect(fileOf(durable).readAsBytesSync(), bytes);
      expect(files(Directory('${durable.path}/import/staging')), isNotEmpty);
    });
  });

  group('what is deleted', () {
    test(
      'the generation of the file goes, a newer one and others stay',
      () async {
        final epoch = await seed(durable, scope);
        // The same account's NEWER generation, another account, another server and another
        // phone folder: all staged for real.
        final newer = areaOf(durable, scope, epoch + 1);
        await staging.stage(newer, 'newer', ['n-file']);
        final bea = areaOf(durable, otherAccount, 0);
        await staging.stage(bea, 'bea-b', ['bea-file']);
        final away = areaOf(durable, otherServer, 0);
        await staging.stage(away, 'away-b', ['away-file']);
        await seed(other, scope, id: 'o1');
        final survivors = [
          ...files(newer.accountDirectory),
          ...files(bea.accountDirectory),
          ...files(away.accountDirectory),
          ...files(Directory('${other.path}/import/staging')),
        ];
        expect(survivors, isNotEmpty);

        final result = await signOutOf(durable, scope).run();

        expect(result.state, ImportSignOutState.clean);
        expect(files(areaOf(durable, scope, epoch).accountDirectory), isEmpty);
        expect([
          ...files(newer.accountDirectory),
          ...files(bea.accountDirectory),
          ...files(away.accountDirectory),
          ...files(Directory('${other.path}/import/staging')),
        ], survivors);
        // The other phone folder's queue was not fenced either.
        final untouched = await open(other, scope);
        expect(await untouched.isFenced(), isFalse);
        expect(await untouched.batches(), hasLength(1));
        await untouched.close();
      },
    );

    test('a_copy_that_finishes_after_the_sign_out_leaves_no_bytes', () async {
      await seed(durable, scope);
      final live = await open(durable, scope);
      final area = areaOf(durable, scope, live.epoch);
      final gate = Completer<void>();
      final reached = Completer<void>();
      final copy = area.stageShare('late', [
        staging.custom('late-file', () async* {
          yield List<int>.filled(4, 1);
          reached.complete();
          await gate.future;
          yield List<int>.filled(4, 2);
        }),
      ], mayCreate: () async => !await live.isFenced());
      await reached.future;

      final result = await signOutOf(durable, scope).run();
      gate.complete();
      Object? failure;
      try {
        await copy;
      } on Object catch (error) {
        failure = error;
      }

      expect(result.state, ImportSignOutState.clean);
      expect(failure, isNotNull, reason: 'a copy past the fence is stopped');
      expect(files(area.accountDirectory), isEmpty);
      // It wrote nothing into the fenced queue either.
      final later = await open(durable, scope);
      expect(await later.batches(), isEmpty);
      await later.close();
      await live.close();
    });
  });

  group('a failure before the fence is written', () {
    Future<void> unreadable(Directory d) =>
        Process.run('chmod', ['000', fileOf(d).path]);
    Future<void> readable(Directory d) =>
        Process.run('chmod', ['644', fileOf(d).path]);

    test('the next finish still tears the account down', () async {
      final epoch = await seed(durable, scope);
      // The queue cannot be opened at sign-out (a transient fault): no fence is written.
      await unreadable(durable);
      final failed = await signOutOf(durable, scope).run();
      await readable(durable);
      expect(failed.isOwed, isTrue);
      expect(files(Directory('${durable.path}/import/staging')), isNotEmpty);

      // The account signs in again and the owed cleanup runs.
      final later = await signOutOf(durable, scope).finishOwed();

      expect(later.state, ImportSignOutState.clean);
      expect(files(Directory('${durable.path}/import/staging')), isEmpty);
      final reopened = await open(durable, scope);
      expect(reopened.epoch, epoch + 1);
      expect(await reopened.batches(), isEmpty);
      await reopened.close();
    });

    test(
      'the intent is recorded first, the file untouched, the account blocked',
      () async {
        await seed(durable, scope);
        final bytes = fileOf(durable).readAsBytesSync();
        await unreadable(durable);

        final failed = await signOutOf(durable, scope).run();
        await readable(durable);

        expect(failed.state, ImportSignOutState.unreadable);
        expect(importSignOutPending(durable), isTrue);
        expect(fileOf(durable).readAsBytesSync(), bytes);
        final queue = await open(durable, scope);
        expect(await queue.isFenced(), isFalse, reason: 'no fence was written');
        await queue.close();
      },
    );

    test('a restart finds the account blocked for the viewer', () async {
      await seed(durable, scope);
      await unreadable(durable);
      await signOutOf(durable, scope).run();
      await readable(durable);
      var opened = 0;
      // New objects, as after a restart: the holder never even looks at the file.
      final holder = ImportQueueHolder(
        file: fileOf(durable),
        scope: scope,
        stamp: () => const ImportSessionStamp(
          scope: scope,
          household: 'h1',
          tokenGeneration: 1,
          aclEpoch: 0,
        ),
        open: (file, scope) async {
          opened++;
          return openExistingImportQueue(file, scope);
        },
      );

      await holder.start();

      expect(holder.offered.value, isFalse);
      expect(opened, 0);
      await holder.dispose();
    });

    test(
      'the other account is not blocked and nothing of it changes',
      () async {
        await seed(durable, scope);
        await seed(other, otherAccount);
        final bytes = fileOf(other).readAsBytesSync();
        final staged = files(Directory('${other.path}/import/staging'));
        await unreadable(durable);

        await signOutOf(durable, scope).run();
        await readable(durable);

        expect(importSignOutPending(durable), isTrue);
        expect(importSignOutPending(other), isFalse);
        expect(fileOf(other).readAsBytesSync(), bytes);
        expect(files(Directory('${other.path}/import/staging')), staged);
      },
    );

    test(
      'a lock another process holds blocks the fence; it is finished after',
      () async {
        final epoch = await seed(durable, scope);
        final holder = sqlite3.open(fileOf(durable).path)
          ..execute('BEGIN EXCLUSIVE');
        final signOut = ImportSignOut(
          durable: durable,
          scope: scope,
          open: (f, s) => openExistingImportQueueForSignOut(
            f,
            s,
            busyTimeout: const Duration(milliseconds: 50),
          ),
        );

        final failed = await signOut.run();
        holder
          ..execute('ROLLBACK')
          ..close();

        expect(failed.isOwed, isTrue);
        expect(importSignOutPending(durable), isTrue);
        expect(files(Directory('${durable.path}/import/staging')), isNotEmpty);

        final done = await signOutOf(durable, scope).finishOwed();

        expect(done.state, ImportSignOutState.clean);
        expect(importSignOutPending(durable), isFalse);
        expect(files(Directory('${durable.path}/import/staging')), isEmpty);
        // A fresh queue is made normally afterwards, on the next generation.
        final fresh = await open(durable, scope);
        expect(fresh.epoch, epoch + 1);
        await fresh.createBatch(
          id: 'new',
          owner: scope,
          householdId: 'h1',
          createdAt: DateTime.utc(2026, 2, 1),
        );
        expect(await fresh.batches(), hasLength(1));
        await fresh.close();
      },
    );

    test(
      'an intent for a generation that is gone deletes nothing newer',
      () async {
        final epoch = await seed(durable, scope);
        await signOutOf(durable, scope).run();
        // The next generation works; a stale intent for the old one turns up (its removal had
        // failed).
        final fresh = await open(durable, scope);
        expect(fresh.epoch, epoch + 1);
        await fresh.close();
        final newer = areaOf(durable, scope, epoch + 1);
        await staging.stage(newer, 'new', ['new-file']);
        File(importSignOutIntentFor(durable).path)
            .writeAsStringSync('{"version":1,"epoch":$epoch}');
        final bytes = fileOf(durable).readAsBytesSync();
        final survivors = files(newer.accountDirectory);

        final result = await signOutOf(durable, scope).finishOwed();

        expect(result.state, ImportSignOutState.clean);
        expect(importSignOutPending(durable), isFalse);
        expect(files(newer.accountDirectory), survivors);
        expect(fileOf(durable).readAsBytesSync(), bytes);
      },
    );

    test(
      'a file pinned to another account is never written and the intent stands',
      () async {
        await seed(durable, otherAccount);
        final bytes = fileOf(durable).readAsBytesSync();

        final result = await signOutOf(durable, scope).run();

        expect(result.state, ImportSignOutState.unreadable);
        expect(fileOf(durable).readAsBytesSync(), bytes);
        expect(importSignOutPending(durable), isTrue);
      },
    );

    test('an unpinned file stays unreadable: nothing is claimed, deleted or cleared', () async {
      await seed(durable, scope);
      sqlite3.open(fileOf(durable).path)
        ..execute('DELETE FROM import_scope')
        ..close();
      final bytes = fileOf(durable).readAsBytesSync();
      final modified = fileOf(durable).lastModifiedSync();
      final staged = files(Directory('${durable.path}/import/staging'));
      final listing = everything(fileOf(durable).parent)
        ..removeWhere((p) => p.contains('/sign-out.intent'));

      final result = await signOutOf(durable, scope).run();

      expect(result.state, ImportSignOutState.unreadable);
      expect(fileOf(durable).readAsBytesSync(), bytes);
      expect(fileOf(durable).lastModifiedSync(), modified);
      final check = sqlite3.open(fileOf(durable).path, mode: OpenMode.readOnly);
      expect(
        check.select('SELECT count(*) AS n FROM import_scope').single['n'],
        0,
        reason: 'no scope row was inserted',
      );
      check.close();
      expect(
        everything(fileOf(durable).parent)
          ..removeWhere((p) => p.contains('/sign-out.intent')),
        listing,
        reason: 'no sidecar appeared',
      );
      // Bytes kept, intent kept: the account stays blocked.
      expect(files(Directory('${durable.path}/import/staging')), staged);
      expect(importSignOutPending(durable), isTrue);
    });

    test('the file of another account keeps its mtime too', () async {
      await seed(durable, otherAccount);
      final modified = fileOf(durable).lastModifiedSync();
      final listing = everything(fileOf(durable).parent)
        ..removeWhere((p) => p.contains('/sign-out.intent'));

      await signOutOf(durable, scope).run();

      expect(fileOf(durable).lastModifiedSync(), modified);
      expect(
        everything(fileOf(durable).parent)
          ..removeWhere((p) => p.contains('/sign-out.intent')),
        listing,
      );
    });

    test('no queue file, staged bytes, epoch unknown: bytes and intent kept, blocked', () async {
      await seed(durable, scope);
      fileOf(durable).deleteSync();
      final staged = files(Directory('${durable.path}/import/staging'));

      final result = await signOutOf(durable, scope).run();

      expect(result.state, ImportSignOutState.owed);
      expect(fileOf(durable).existsSync(), isFalse, reason: 'no queue is made');
      expect(files(Directory('${durable.path}/import/staging')), staged);
      expect(importSignOutPending(durable), isTrue);
      // Asking again changes nothing: the account stays blocked.
      expect(
        (await signOutOf(durable, scope).finishOwed()).state,
        ImportSignOutState.owed,
      );
      expect(files(Directory('${durable.path}/import/staging')), staged);
    });

    test(
      'no queue file and no staged data: clean, intent cleared, nothing made',
      () async {
        Directory('${durable.path}/import/staging').createSync(recursive: true);
        final before = everything(root);

        final result = await signOutOf(durable, scope).run();

        expect(result.state, ImportSignOutState.absent);
        expect(importSignOutPending(durable), isFalse);
        expect(everything(root), before);
        expect(fileOf(durable).existsSync(), isFalse);
      },
    );

    test(
      'a known epoch deletes that epoch and older, never a newer one',
      () async {
        final epoch = await seed(durable, scope);
        fileOf(durable).deleteSync();
        final newer = areaOf(durable, scope, epoch + 1);
        await staging.stage(newer, 'newer', ['n-file']);
        final survivors = files(newer.accountDirectory);
        File(importSignOutIntentFor(durable).path)
            .writeAsStringSync('{"version":1,"epoch":$epoch}');

        final result = await signOutOf(durable, scope).finishOwed();

        expect(result.state, ImportSignOutState.absent);
        expect(files(areaOf(durable, scope, epoch).accountDirectory), isEmpty);
        expect(files(newer.accountDirectory), survivors);
        expect(importSignOutPending(durable), isFalse);
      },
    );

    test('a file with no schema and staged bytes: kept and blocked; with none: clean', () async {
      final epoch = await seed(durable, scope);
      fileOf(durable).deleteSync();
      fileOf(durable).writeAsBytesSync(const []);
      final staged = files(Directory('${durable.path}/import/staging'));

      final owed = await signOutOf(durable, scope).run();

      expect(owed.state, ImportSignOutState.owed);
      expect(files(Directory('${durable.path}/import/staging')), staged);
      expect(importSignOutPending(durable), isTrue);
      expect(fileOf(durable).lengthSync(), 0);

      // The same file with nothing staged is no queue and nothing is owed.
      Directory('${durable.path}/import/staging').deleteSync(recursive: true);
      Directory('${durable.path}/import/staging').createSync();
      File(importSignOutIntentFor(durable).path).deleteSync();
      final clean = await signOutOf(durable, scope).run();
      expect(clean.state, ImportSignOutState.absent);
      expect(importSignOutPending(durable), isFalse);
      expect(fileOf(durable).lengthSync(), 0);
      expect(epoch, 0);
    });

    test('no import folder at all: no intent and nothing made', () async {
      final before = everything(root);
      await signOutOf(durable, scope).run();
      expect(importSignOutPending(durable), isFalse);
      expect(everything(root), before);
    });
  });

  group('what is owed', () {
    // Makes [dir] impossible to empty: a read-only folder with a file in it, as a busy volume
    // refuses a delete.
    Future<void> lock(Directory dir) async {
      Directory('${dir.path}/inner').createSync();
      File('${dir.path}/inner/f').writeAsStringSync('x');
      await Process.run('chmod', ['555', '${dir.path}/inner']);
    }

    Future<void> unlock(Directory dir) =>
        Process.run('chmod', ['755', '${dir.path}/inner']);

    test('a_failed_delete_keeps_the_fence_and_is_finished_later', () async {
      final epoch = await seed(durable, scope);
      final area = areaOf(durable, scope, epoch);
      final batch = Directory('${area.accountDirectory.path}/b1');
      await lock(batch);

      final result = await signOutOf(durable, scope).run();

      expect(result.state, ImportSignOutState.owed);
      expect(result.isOwed, isTrue);
      expect(importSignOutPending(durable), isTrue, reason: 'partial: kept');
      // The fence is in the file: a handle opened now (a restart) can make no new work, and
      // the viewer does not offer the queue.
      final restarted = await open(durable, scope);
      expect(await restarted.isFenced(), isTrue);
      await expectLater(
        restarted.createBatch(
          id: 'late',
          owner: scope,
          householdId: 'h1',
          createdAt: DateTime.utc(2026, 1, 2),
        ),
        throwsA(isA<ImportAccountClosing>()),
      );
      await restarted.close();
      expect(
        files(area.accountDirectory),
        isNotEmpty,
        reason: 'the bytes it could not delete are still reported, not dropped',
      );

      // Retried while it still fails: still owed, never reported clean.
      expect(
        (await signOutOf(durable, scope).finishOwed()).state,
        ImportSignOutState.owed,
      );

      await unlock(batch);
      final done = await signOutOf(durable, scope).finishOwed();

      expect(done.state, ImportSignOutState.clean);
      expect(importSignOutPending(durable), isFalse);
      expect(files(area.accountDirectory), isEmpty);
      final later = await open(durable, scope);
      expect(later.epoch, epoch + 1);
      expect(await later.isFenced(), isFalse);
      await later.close();
    });

    test('a_restart_after_a_sign_out_resumes_nothing_of_the_account', () async {
      final epoch = await seed(durable, scope);
      final batch = Directory(
        '${areaOf(durable, scope, epoch).accountDirectory.path}/b1',
      );
      await lock(batch);
      await signOutOf(durable, scope).run();

      final restarted = await open(durable, scope);
      // Every batch is stopped: nothing is to be sent, and nothing new is claimed.
      expect([
        for (final b in await restarted.batches()) b.state,
      ], everyElement('cancelled'));
      expect(await restarted.isFenced(), isTrue);
      await restarted.close();
      await unlock(batch);
    });

    test('finishing_an_unfenced_queue_writes_nothing', () async {
      await seed(durable, scope);
      final bytes = fileOf(durable).readAsBytesSync();

      final result = await signOutOf(durable, scope).finishOwed();

      expect(result.state, ImportSignOutState.clean);
      expect(result.report, isNull);
      expect(fileOf(durable).readAsBytesSync(), bytes);
      expect(files(Directory('${durable.path}/import/staging')), hasLength(3));
    });

    test('finishing_with_no_file_makes_none', () async {
      final before = everything(root);
      final result = await signOutOf(durable, scope).finishOwed();
      expect(result.state, ImportSignOutState.absent);
      expect(everything(root), before);
    });

    test('two_sign_outs_at_once_end_clean_and_neither_throws', () async {
      await seed(durable, scope);
      final both = await Future.wait([
        signOutOf(durable, scope).run(),
        signOutOf(durable, scope).run(),
      ]);
      final last = await signOutOf(durable, scope).run();
      expect(both.map((r) => r.state), contains(ImportSignOutState.clean));
      expect(last.state, isNot(ImportSignOutState.unreadable));
      expect(files(Directory('${durable.path}/import/staging')), isEmpty);
    });
  });
}
