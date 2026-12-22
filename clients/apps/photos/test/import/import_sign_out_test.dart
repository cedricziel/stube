import 'dart:async';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_cancellation.dart';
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
final class _NoAborts implements UploadAborter {
  const _NoAborts(this.scope);

  @override
  final AccountScope scope;

  @override
  Future<void> abort(String uploadPath) async =>
      throw StateError('no session to abort with');
}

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

  // The account's owner database (`import-owner`) holds no data, only a lock: a pass that works
  // on an import folder takes it, so it is not part of "what the pass left on disk".
  List<String> everything(Directory d) => [
    if (d.existsSync())
      for (final e in d.listSync(recursive: true, followLinks: false))
        if (!e.path.contains('/import-owner')) e.path,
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

      // Asking again, and an ordinary open of the viewer, change nothing: the file is not pinned
      // and its remaining batch is not resumed while the intent stands.
      expect(
        (await signOutOf(durable, scope).finishOwed()).state,
        ImportSignOutState.unreadable,
      );
      var opened = 0;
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
      expect(fileOf(durable).readAsBytesSync(), bytes);
      expect(files(Directory('${durable.path}/import/staging')), staged);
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

  group('the marker belongs to the pass that wrote it', () {
    test('a pass held while a newer sign-out replaces the marker clears nothing of the new one', () async {
      await seed(durable, scope);
      final reached = Completer<void>();
      final held = Completer<void>();
      final slow = ImportSignOut(
        durable: durable,
        scope: scope,
        open: (file, scope) async {
          reached.complete();
          await held.future;
          return openExistingImportQueueForSignOut(file, scope);
        },
      );
      final first = slow.run();
      await reached.future;
      final firstMarker = (await readSignOutIntent(durable))!;
      // A newer sign-out of the account: the first marker is cleared by its owner and a new
      // one recorded, while the first pass is still working.
      expect(await clearSignOutIntent(durable, firstMarker), isTrue);
      final newer = (await recordSignOutIntent(durable))!;
      expect(newer.id, isNotNull);
      expect(newer.id, isNot(firstMarker.id));
      final staged = files(Directory('${durable.path}/import/staging'));

      held.complete();
      final result = await first;

      // The first pass found the marker was no longer its own and touched nothing.
      expect(result.state, ImportSignOutState.superseded);
      expect(files(Directory('${durable.path}/import/staging')), staged);
      expect(importSignOutPending(durable), isTrue);
      expect((await readSignOutIntent(durable))!.id, newer.id);
      // The newer sign-out's own pass finishes and clears its own marker.
      final later = await signOutOf(durable, scope).finishOwed();
      expect(later.state, ImportSignOutState.clean);
      expect(importSignOutPending(durable), isFalse);
    });

    test('a pass held before it opens, whose cleanup was finished elsewhere, leaves the new generation alone', () async {
      await seed(durable, scope);
      // A sign-out began and could not finish: the marker stands, with no epoch noted yet.
      await recordSignOutIntent(durable);
      final reached = Completer<void>();
      final held = Completer<void>();
      final stale = ImportSignOut(
        durable: durable,
        scope: scope,
        open: (file, scope) async {
          reached.complete();
          await held.future;
          return openExistingImportQueueForSignOut(file, scope);
        },
      );
      final pass = stale.finishOwed();
      await reached.future;
      final read = (await readSignOutIntent(durable))!;

      // Another instance finishes the cleanup and clears the marker; the account then works on
      // the next generation, with new staged work.
      final elsewhere = await open(durable, scope);
      final oldEpoch = elsewhere.epoch;
      final report = await ImportCancellation(
        queue: elsewhere,
        uploads: const _NoAborts(scope),
        area: areaOf(durable, scope, oldEpoch),
      ).signOut();
      expect(report.clean, isTrue);
      await elsewhere.close();
      expect(await clearSignOutIntent(durable, read), isTrue);
      final fresh = await open(durable, scope);
      expect(fresh.epoch, oldEpoch + 1);
      final at = DateTime.utc(2026, 2, 1);
      await fresh.createBatch(
        id: 'new',
        owner: scope,
        householdId: 'h1',
        createdAt: at,
        confirmedAt: at,
      );
      await fresh.addItem(
        id: 'new-i',
        batchId: 'new',
        part: 'single',
        stagedName: 'new-file',
        displayName: 'new.jpg',
        mediaType: 'image/jpeg',
        size: 10,
      );
      await fresh.close();
      final newArea = areaOf(durable, scope, oldEpoch + 1);
      await staging.stage(newArea, 'new', ['new-file']);
      final survivors = files(newArea.accountDirectory);
      expect(survivors, isNotEmpty);

      held.complete();
      final result = await pass;

      // The stale pass touched nothing: the new generation's bytes, rows and epoch stand, it
      // is not fenced, and the account is not blocked.
      expect(files(newArea.accountDirectory), survivors);
      final look = await open(durable, scope);
      expect(look.epoch, oldEpoch + 1);
      expect(await look.isFenced(), isFalse);
      expect((await look.batches()).map((b) => b.id), ['new']);
      await look.close();
      expect(importSignOutPending(durable), isFalse);
      expect(result.state, ImportSignOutState.superseded);
      expect(result.isOwed, isFalse);
    });

    test('a stale retry clears and amends nothing it does not own', () async {
      await seed(durable, scope);
      final stale = (await recordSignOutIntent(durable))!;
      await clearSignOutIntent(durable, stale);
      final newer = (await recordSignOutIntent(durable))!;
      final intentFile = File(importSignOutIntentFor(durable).path);
      final bytes = intentFile.readAsBytesSync();

      expect(await clearSignOutIntent(durable, stale), isFalse);
      await noteSignOutIntentEpoch(durable, stale, 7);

      expect(intentFile.readAsBytesSync(), bytes);
      expect((await readSignOutIntent(durable))!.id, newer.id);
      // Retrying a cleared one is harmless too: nothing is written back.
      await clearSignOutIntent(durable, newer);
      expect(await clearSignOutIntent(durable, newer), isTrue);
      await noteSignOutIntentEpoch(durable, newer, 7);
      expect(intentFile.existsSync(), isFalse);
    });

    test('two passes of one account run one after the other, whichever objects run them', () async {
      await seed(durable, scope);
      final reached = <int>[];
      final held = Completer<void>();
      final firstIn = Completer<void>();
      ImportSignOut pass(int n) => ImportSignOut(
        durable: durable,
        scope: scope,
        open: (file, scope) async {
          reached.add(n);
          if (n == 1) {
            firstIn.complete();
            await held.future;
          }
          return openExistingImportQueueForSignOut(file, scope);
        },
      );
      final a = pass(1).run();
      await firstIn.future;
      final b = pass(2).finishOwed();
      await pumpEventQueue();
      expect(reached, [1], reason: 'the second pass waits for the first');

      held.complete();
      final results = await Future.wait([a, b]);

      expect(reached, [1, 2]);
      expect(results[0].state, ImportSignOutState.clean);
      // The second pass found nothing left of the cleanup it was waiting for.
      expect(results[1].state, ImportSignOutState.clean);
      expect(importSignOutPending(durable), isFalse);
      expect(files(Directory('${durable.path}/import/staging')), isEmpty);
    });

    test('another account does not wait for a pass that is held', () async {
      await seed(durable, scope);
      await seed(other, otherAccount);
      final held = Completer<void>();
      final firstIn = Completer<void>();
      final slow = ImportSignOut(
        durable: durable,
        scope: scope,
        open: (file, scope) async {
          firstIn.complete();
          await held.future;
          return openExistingImportQueueForSignOut(file, scope);
        },
      );
      final a = slow.run();
      await firstIn.future;

      final theirs = await signOutOf(other, otherAccount).run();

      expect(theirs.state, ImportSignOutState.clean);
      expect(files(Directory('${other.path}/import/staging')), isEmpty);
      expect(
        files(Directory('${durable.path}/import/staging')),
        isNotEmpty,
        reason: 'the held one is not done',
      );
      held.complete();
      expect((await a).state, ImportSignOutState.clean);
    });

    test(
      'the temporary file is uniquely named: a leftover cannot block it',
      () async {
        await seed(durable, scope);
        // What a crashed write of an older build left at the old fixed name.
        Directory('${importSignOutIntentFor(durable).path}.tmp').createSync();

        final intent = await recordSignOutIntent(durable);

        expect(intent, isNotNull);
        expect(
          File(importSignOutIntentFor(durable).path).existsSync(),
          isTrue,
          reason: 'the intent is on disk, not only in memory',
        );
        expect(
          fileOf(durable).parent
              .listSync()
              .whereType<File>()
              .where((f) => f.path.endsWith('.tmp')),
          isEmpty,
          reason: 'no temporary file is left behind',
        );
      },
    );

    test('an intent carrying no id (an older build) is still cleared by its own pass', () async {
      await seed(durable, scope);
      File(importSignOutIntentFor(durable).path)
          .writeAsStringSync('{"version":1,"epoch":null}');

      final result = await signOutOf(durable, scope).finishOwed();

      expect(result.state, ImportSignOutState.clean);
      expect(importSignOutPending(durable), isFalse);
    });
  });

  group('when the marker cannot be written either', () {
    Directory stagingOf(Directory d) => Directory('${d.path}/import/staging');
    Future<void> lockFolder() =>
        Process.run('chmod', ['555', fileOf(durable).parent.path]);
    Future<void> unlockFolder() =>
        Process.run('chmod', ['755', fileOf(durable).parent.path]);

    ImportSignOut failingOpen() => ImportSignOut(
      durable: durable,
      scope: scope,
      open: (file, scope) async => throw StateError('storage is failing'),
    );

    tearDown(forgetUnrecordedSignOutIntents);

    test(
      'the account stays blocked in this process and nothing is deleted',
      () async {
        await seed(durable, scope);
        final staged = files(stagingOf(durable));
        await lockFolder();

        final result = await failingOpen().run();
        await unlockFolder();

        expect(result.state, ImportSignOutState.unreadable);
        expect(
          File(importSignOutIntentFor(durable).path).existsSync(),
          isFalse,
          reason: 'nothing could be written',
        );
        // Blocked all the same, for the viewer and the writer's gate.
        expect(importSignOutPending(durable), isTrue);
        expect(importSignOutPendingBeside(fileOf(durable)), isTrue);
        expect(files(stagingOf(durable)), staged);
        // Once storage works, the next pass finishes the cleanup and lifts the block.
        final later = await signOutOf(durable, scope).finishOwed();
        expect(later.state, ImportSignOutState.clean);
        expect(importSignOutPending(durable), isFalse);
        expect(files(stagingOf(durable)), isEmpty);
      },
    );

    test(
      'a marker kept in memory is cleared when nothing is left to clean',
      () async {
        // No queue and nothing staged: the pass has nothing to delete, with storage still failing.
        fileOf(durable).parent.createSync(recursive: true);
        await lockFolder();

        final result = await signOutOf(durable, scope).run();
        final pendingAfter = importSignOutPending(durable);
        await unlockFolder();

        expect(result.state, ImportSignOutState.absent);
        expect(
          pendingAfter,
          isFalse,
          reason: 'the memory marker went with its pass',
        );
      },
    );

    test('a marker kept in memory is written to disk once storage is back, and then the fence goes ahead', () async {
      final epoch = await seed(durable, scope);
      await lockFolder();
      var opens = 0;
      final signOut = ImportSignOut(
        durable: durable,
        scope: scope,
        open: (file, scope) async {
          opens++;
          // Storage is back by the time the queue is opened.
          await unlockFolder();
          return openExistingImportQueueForSignOut(file, scope);
        },
      );

      final result = await signOut.run();

      expect(opens, 1, reason: 'the fence was still attempted');
      expect(result.state, ImportSignOutState.clean);
      expect(importSignOutPending(durable), isFalse);
      expect(files(stagingOf(durable)), isEmpty);
      final later = await open(durable, scope);
      expect(later.epoch, epoch + 1);
      await later.close();
    });

    test('a later record writes the memory-only marker to disk', () async {
      await seed(durable, scope);
      await lockFolder();
      final first = (await recordSignOutIntent(durable))!;
      await unlockFolder();

      final again = (await recordSignOutIntent(durable))!;

      expect(again.id, first.id);
      expect(File(importSignOutIntentFor(durable).path).existsSync(), isTrue);
      forgetUnrecordedSignOutIntents();
      expect(
        importSignOutPending(durable),
        isTrue,
        reason: 'it is on disk now',
      );
    });

    test('across a restart nothing is owed: the bytes stay, unfenced (the documented limit)', () async {
      await seed(durable, scope);
      final staged = files(stagingOf(durable));
      await lockFolder();
      await failingOpen().run();
      await unlockFolder();

      forgetUnrecordedSignOutIntents();

      expect(importSignOutPending(durable), isFalse);
      expect(files(stagingOf(durable)), staged, reason: 'nothing was deleted');
      final queue = await open(durable, scope);
      expect(await queue.isFenced(), isFalse);
      await queue.close();
    });
  });

  // A pass destroys nothing (no fence, no deleted byte, no epoch moved) unless the marker that
  // stands ON DISK carries this pass's id and the epoch it works on. A marker kept in memory
  // blocks the account and authorizes nothing.
  group('a pass destroys only what a durable marker pinned', () {
    Directory stagingOf(Directory d) => Directory('${d.path}/import/staging');
    tearDown(() {
      signOutIntentFault = null;
      forgetUnrecordedSignOutIntents();
    });

    // The queue of [durable] as a fresh handle sees it.
    Future<(int, bool)> look() async {
      final q = await open(durable, scope);
      try {
        return (q.epoch, await q.isFenced());
      } finally {
        await q.close();
      }
    }

    test('an epoch that cannot be recorded stops the pass before anything moves, and the retry keeps newer bytes', () async {
      final epoch = await seed(durable, scope);
      final newer = areaOf(durable, scope, epoch + 1);
      await staging.stage(newer, 'newer', ['n-file']);
      final newerFiles = files(newer.accountDirectory);
      final oldFiles = files(areaOf(durable, scope, epoch).accountDirectory);
      // The marker is on disk; storage fails once the queue is opened, so the epoch cannot be
      // written (and the marker could not be cleared either).
      final failing = ImportSignOut(
        durable: durable,
        scope: scope,
        open: (file, scope) async {
          // Storage fails for the epoch and for the clear once the queue is open.
          signOutIntentFault = (op) async {
            if (op == 'epoch' || op == 'clear') throw StateError(op);
          };
          return openExistingImportQueueForSignOut(file, scope);
        },
      );

      final first = await failing.run();
      signOutIntentFault = null;

      expect(first.state, ImportSignOutState.owed);
      expect(importSignOutPending(durable), isTrue);
      expect(await look(), (epoch, false), reason: 'no fence, no new epoch');
      expect(files(areaOf(durable, scope, epoch).accountDirectory), oldFiles);
      expect(files(newer.accountDirectory), newerFiles);

      final retry = await signOutOf(durable, scope).finishOwed();

      expect(retry.state, ImportSignOutState.clean);
      expect(files(areaOf(durable, scope, epoch).accountDirectory), isEmpty);
      expect(
        files(newer.accountDirectory),
        newerFiles,
        reason: 'a later generation is never the one that was owed',
      );
      expect(importSignOutPending(durable), isFalse);
    });

    void failWrites() => signOutIntentFault = (op) async {
      if (op == 'write') throw StateError(op);
    };

    test('a marker kept in memory blocks the account and deletes nothing, and is finished once storage is back', () async {
      final epoch = await seed(durable, scope);
      final newer = areaOf(durable, scope, epoch + 1);
      await staging.stage(newer, 'newer', ['n-file']);
      final newerFiles = files(newer.accountDirectory);
      final staged = files(areaOf(durable, scope, epoch).accountDirectory);
      // Marker writes fail for the whole pass: it only exists in memory, epoch included.
      failWrites();

      final result = await signOutOf(durable, scope).run();

      expect(result.state, ImportSignOutState.owed);
      expect(importSignOutPending(durable), isTrue);
      expect(await look(), (
        epoch,
        true,
      ), reason: 'only the fence was written, nothing else moved');
      expect(files(areaOf(durable, scope, epoch).accountDirectory), staged);

      // Storage still failing on the retry: still owed, still nothing moved.
      final again = await signOutOf(durable, scope).finishOwed();
      expect(again.state, ImportSignOutState.owed);
      expect(await look(), (epoch, true));
      expect(files(areaOf(durable, scope, epoch).accountDirectory), staged);

      // Storage is back: the epoch the memory marker knows is written to disk and read back
      // first, then the generation is torn down, and nothing newer is touched.
      signOutIntentFault = null;
      final recovered = await signOutOf(durable, scope).finishOwed();

      expect(recovered.state, ImportSignOutState.clean);
      expect(files(areaOf(durable, scope, epoch).accountDirectory), isEmpty);
      expect(files(newer.accountDirectory), newerFiles);
      expect(importSignOutPending(durable), isFalse);
      expect(File(importSignOutIntentFor(durable).path).existsSync(), isFalse);
      expect(await look(), (epoch + 1, false));
    });

    test('no queue and a marker only in memory: the epoch it carries deletes nothing', () async {
      final epoch = await seed(durable, scope);
      fileOf(durable).deleteSync();
      final staged = files(stagingOf(durable));
      signOutIntentFault = (op) async {
        if (op == 'write') throw StateError(op);
      };
      final own = (await recordSignOutIntent(durable))!;
      // The epoch cannot reach the disk either: the marker, with the epoch, lives in memory only.
      expect(await noteSignOutIntentEpoch(durable, own, epoch), isFalse);
      final read = (await readSignOutIntent(durable))!;
      expect(read.epoch, epoch);

      final result = await signOutOf(durable, scope).finishOwed();

      expect(result.state, ImportSignOutState.owed);
      expect(files(stagingOf(durable)), staged);
      expect(importSignOutPending(durable), isTrue);
    });

    test('no queue: a known epoch in memory is written to disk before anything is deleted, and newer bytes stay', () async {
      final epoch = await seed(durable, scope);
      fileOf(durable).deleteSync();
      final newer = areaOf(durable, scope, epoch + 1);
      await staging.stage(newer, 'newer', ['n-file']);
      final newerFiles = files(newer.accountDirectory);
      failWrites();
      final own = (await recordSignOutIntent(durable))!;
      expect(await noteSignOutIntentEpoch(durable, own, epoch), isFalse);
      final old = files(areaOf(durable, scope, epoch).accountDirectory);

      final stuck = await signOutOf(durable, scope).finishOwed();
      expect(stuck.state, ImportSignOutState.owed);
      expect(files(areaOf(durable, scope, epoch).accountDirectory), old);

      signOutIntentFault = null;
      final recovered = await signOutOf(durable, scope).finishOwed();

      expect(recovered.state, ImportSignOutState.absent);
      expect(files(areaOf(durable, scope, epoch).accountDirectory), isEmpty);
      expect(files(newer.accountDirectory), newerFiles);
      expect(importSignOutPending(durable), isFalse);
    });

    test('a different epoch pinned on disk is never overwritten by the one in memory', () async {
      final epoch = await seed(durable, scope);
      final own = (await recordSignOutIntent(durable))!;
      expect(await noteSignOutIntentEpoch(durable, own, epoch + 5), isTrue);
      final staged = files(stagingOf(durable));

      // The marker on disk names another generation than the queue's: nothing is deleted, the
      // marker is not rewritten, and the account stays blocked.
      final result = await signOutOf(durable, scope).finishOwed();

      expect(result.state, ImportSignOutState.owed);
      expect(files(stagingOf(durable)), staged);
      expect((await readSignOutIntent(durable))!.epoch, epoch + 5);
      expect(await look(), (epoch, false));
    });

    test('an epoch pinned by a marker is never replaced', () async {
      await seed(durable, scope);
      final own = (await recordSignOutIntent(durable))!;
      expect(await noteSignOutIntentEpoch(durable, own, 0), isTrue);

      expect(await noteSignOutIntentEpoch(durable, own, 3), isFalse);

      expect((await readSignOutIntent(durable))!.epoch, 0);
      expect(
        await noteSignOutIntentEpoch(durable, own, 0),
        isTrue,
        reason: 'the same epoch is already pinned',
      );
    });

    test(
      'an epoch is not pinned on a marker another sign-out owns, or on none',
      () async {
        await seed(durable, scope);
        final own = (await recordSignOutIntent(durable))!;
        expect(await clearSignOutIntent(durable, own), isTrue);
        expect(await noteSignOutIntentEpoch(durable, own, 0), isFalse);
        final newer = (await recordSignOutIntent(durable))!;

        expect(await noteSignOutIntentEpoch(durable, own, 0), isFalse);

        expect((await readSignOutIntent(durable))!.id, newer.id);
        expect((await readSignOutIntent(durable))!.epoch, isNull);
      },
    );

    test('a null open held while the marker is replaced deletes nothing of the newer work', () async {
      final epoch = await seed(durable, scope);
      fileOf(durable).deleteSync();
      final own = (await recordSignOutIntent(durable))!;
      await noteSignOutIntentEpoch(durable, own, epoch);
      final staged = files(stagingOf(durable));
      final reached = Completer<void>();
      final held = Completer<void>();
      final stale = ImportSignOut(
        durable: durable,
        scope: scope,
        open: (file, scope) async {
          reached.complete();
          await held.future;
          return null;
        },
      );

      final pass = stale.finishOwed();
      await reached.future;
      // Another sign-out replaced the marker while the open was held, and the account has new
      // staged work.
      expect(await clearSignOutIntent(durable, own), isTrue);
      final newer = (await recordSignOutIntent(durable))!;
      held.complete();
      final result = await pass;

      expect(result.state, ImportSignOutState.superseded);
      expect(files(stagingOf(durable)), staged);
      expect((await readSignOutIntent(durable))!.id, newer.id);
    });
  });

  // When only the marker's storage fails and the queue file works, the pass writes the fence
  // alone (`signing_out`), so a restarted app finds the queue fenced and resumes nothing. The
  // fence cancels nothing, deletes nothing and moves neither the epoch nor the lease; the later
  // complete cleanup clears it.
  group('a marker that cannot be stored leaves only the fence', () {
    Directory stagingOf(Directory d) => Directory('${d.path}/import/staging');

    tearDown(() {
      signOutIntentFault = null;
      forgetUnrecordedSignOutIntents();
    });

    void failWrites({bool fence = false}) => signOutIntentFault = (op) async {
      if (op == 'write' || (fence && op == 'fence')) {
        throw StateError(op);
      }
    };

    // The scope row as the file holds it, read apart from any queue handle.
    Map<String, Object?> row() {
      final db = sqlite3.open(fileOf(durable).path, mode: OpenMode.readOnly);
      try {
        final r = db
            .select(
              'SELECT epoch, signing_out, teardown_owner, teardown_lease_at '
              'FROM import_scope',
            )
            .single;
        return {
          'epoch': r['epoch'],
          'fenced': r['signing_out'] != 0,
          'owner': r['teardown_owner'],
          'lease': r['teardown_lease_at'],
        };
      } finally {
        db.close();
      }
    }

    Future<List<String>> batchStates() async {
      final q = await open(durable, scope);
      try {
        return [for (final b in await q.batches()) '${b.id}:${b.state}'];
      } finally {
        await q.close();
      }
    }

    test(
      'the fence alone: nothing cancelled, deleted, advanced or leased',
      () async {
        final epoch = await seed(durable, scope);
        final before = row();
        final states = await batchStates();
        final staged = files(stagingOf(durable));
        failWrites();

        final result = await signOutOf(durable, scope).run();

        expect(result.state, ImportSignOutState.owed);
        expect(importSignOutPending(durable), isTrue);
        expect(row(), {...before, 'fenced': true}, reason: 'only signing_out');
        expect(row()['epoch'], epoch);
        expect(await batchStates(), states, reason: 'no batch was cancelled');
        expect(files(stagingOf(durable)), staged);
      },
    );

    test('a marker already on disk adds no fence of its own', () async {
      final epoch = await seed(durable, scope);
      // The marker is on disk; only the epoch write and the clear fail.
      signOutIntentFault = (op) async {
        if (op == 'epoch' || op == 'clear') throw StateError(op);
      };

      final result = await signOutOf(durable, scope).run();

      expect(result.state, ImportSignOutState.owed);
      expect(row()['fenced'], isFalse);
      expect(row()['epoch'], epoch);
    });

    test('a marker replaced while the queue opens fences nothing', () async {
      await seed(durable, scope);
      failWrites();
      final reached = Completer<void>();
      final held = Completer<void>();
      final pass = ImportSignOut(
        durable: durable,
        scope: scope,
        open: (file, scope) async {
          reached.complete();
          await held.future;
          return openExistingImportQueueForSignOut(file, scope);
        },
      ).run();
      await reached.future;
      final own = (await readSignOutIntent(durable))!;
      expect(await clearSignOutIntent(durable, own), isTrue);
      await recordSignOutIntent(durable);
      held.complete();

      final result = await pass;

      expect(result.state, ImportSignOutState.superseded);
      expect(row()['fenced'], isFalse);
    });

    test(
      'an epoch the marker does not share with the queue fences nothing',
      () async {
        final epoch = await seed(durable, scope);
        failWrites();
        final own = (await recordSignOutIntent(durable))!;
        // The memory marker knows another generation than the queue's.
        expect(await noteSignOutIntentEpoch(durable, own, epoch + 5), isFalse);

        final result = await signOutOf(durable, scope).finishOwed();

        expect(result.state, ImportSignOutState.owed);
        expect(row()['fenced'], isFalse);
        expect(row()['epoch'], epoch);
      },
    );

    test('a fence that cannot be written either stays blocked in memory, touching nothing', () async {
      final epoch = await seed(durable, scope);
      final staged = files(stagingOf(durable));
      failWrites(fence: true);

      final result = await signOutOf(durable, scope).run();

      expect(result.state, ImportSignOutState.owed);
      expect(importSignOutPending(durable), isTrue);
      expect(row()['fenced'], isFalse);
      expect(row()['epoch'], epoch);
      expect(files(stagingOf(durable)), staged);
      // After a restart nothing is owed and nothing is fenced: the documented limit.
      forgetUnrecordedSignOutIntents();
      expect(importSignOutPending(durable), isFalse);
    });

    test('after a restart the fence alone is what is cleaned up, and it clears with the epoch moved on', () async {
      final epoch = await seed(durable, scope);
      failWrites();
      await signOutOf(durable, scope).run();
      expect(row()['fenced'], isTrue);
      // The restart: memory is gone, storage works again.
      forgetUnrecordedSignOutIntents();
      signOutIntentFault = null;
      expect(importSignOutPending(durable), isFalse);

      final result = await signOutOf(durable, scope).finishOwed();

      expect(result.state, ImportSignOutState.clean);
      expect(files(stagingOf(durable)), isEmpty);
      expect(row()['fenced'], isFalse);
      expect(row()['epoch'], epoch + 1);
      expect(row()['owner'], isNull);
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
