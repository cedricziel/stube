// One account's backup on this phone, composed for production (mobile-apps 17.1, foreground
// backup): "Back up now" over the real registrar, run start, launcher and ledger, with a
// synthetic library, a real ledger file in a temporary folder and the Files and upload fakes.
// Nothing here touches a platform, a prompt, a device or a real photo.

import 'dart:async';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_run_start.dart';
import 'package:photos/backup/first_run_launcher.dart';
import 'package:photos/backup/foreground_run.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/photos_backup_composition.dart';

import 'support/backup_world.dart';

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupWorld w;

  Future<RunEnded> ends(PhotosBackup backup) async {
    await backup.launcher.settled;
    return backup.launcher.state.result! as RunEnded;
  }

  setUp(() async => w = await BackupWorld.create());
  tearDown(() => w.close());

  test(
    'building it touches nothing: no prompt, library read, request or file',
    () {
      w.makeBackup();

      expect(w.source.enumerations, 0);
      expect(w.requester.requests, 0);
      expect(w.files.nodes.values.where((n) => n.kind == 'file'), isEmpty);
      expect(Directory('${w.dir.path}/app').existsSync(), isFalse);
    },
  );

  test(
    'Back up now runs the registered device: one run, each item once',
    () async {
      final backup = w.makeBackup();
      await w.register(backup);

      expect(await backup.backUpNow(), PhotosBackUpNow.started);
      final ended = await ends(backup);

      expect((ended.uploaded, ended.stopReason), (2, null));
      expect(w.filed(), ['a.jpg', 'b.jpg']);
      expect(w.source.opened.toSet(), {'a', 'b'});
      expect(
        w.progress.last.isFinal,
        isTrue,
        reason: 'the screen hears the run',
      );
      expect(backup.busy, isFalse);
    },
  );

  test('items sent by an earlier run are not sent again', () async {
    final backup = w.makeBackup();
    await w.register(backup);
    await backup.backUpNow();
    await ends(backup);
    final opened = w.source.opened.length;

    expect(await backup.backUpNow(), PhotosBackUpNow.started);
    await ends(backup);

    expect(w.filed(), ['a.jpg', 'b.jpg'], reason: 'no duplicate in Files');
    expect(w.source.opened.length, opened, reason: 'nothing was read again');
  });

  test('two presses at once start one run', () async {
    final backup = w.makeBackup();
    await w.register(backup);
    w.source.hold = Completer<void>();
    w.source.reached = Completer<void>();

    final first = backup.backUpNow();
    final second = backup.backUpNow();
    expect(await first, PhotosBackUpNow.started);
    expect(await second, PhotosBackUpNow.alreadyRunning);
    await w.source.reached!.future;
    expect(backup.busy, isTrue);
    expect(await backup.backUpNow(), PhotosBackUpNow.alreadyRunning);
    w.source.hold!.complete();
    await ends(backup);

    expect(w.source.mostActive, 1);
    expect(w.filed(), ['a.jpg', 'b.jpg']);
  });

  test('access that is off starts nothing and says so', () async {
    final backup = w.makeBackup();
    await w.register(backup);
    w.source.level = LibraryAccess.denied;
    final before = w.source.enumerations;

    await expectLater(
      backup.backUpNow(),
      throwsA(
        isA<PhotosBackupAccessOff>().having(
          (e) => e.access,
          'access',
          LibraryAccess.denied,
        ),
      ),
    );

    expect(w.source.enumerations, before);
    expect(w.requester.requests, 0, reason: 'Back up now never prompts');
    expect(backup.launcher.state.phase, FirstRunPhase.idle);
    expect(backup.busy, isFalse);
  });

  test('a device that was never set up starts nothing', () async {
    final backup = w.makeBackup();

    await expectLater(
      backup.backUpNow(),
      throwsA(
        isA<BackupRunRefused>().having(
          (e) => e.refusal,
          'refusal',
          BackupRunRefusal.setupMissing,
        ),
      ),
    );

    expect(w.source.enumerations, 0);
    expect(backup.busy, isFalse);
  });

  test('a household that changed starts nothing', () async {
    final backup = w.makeBackup();
    await w.register(backup);
    w.household = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60099';

    await expectLater(
      backup.backUpNow(),
      throwsA(
        isA<BackupRunRefused>().having(
          (e) => e.refusal,
          'refusal',
          BackupRunRefusal.householdChanged,
        ),
      ),
    );

    expect(w.source.opened, isEmpty);
    expect(w.filed(), isEmpty);
  });

  group('interruption', () {
    test('stop ends the run; pressing again waits for it, never overlaps, and '
        'sends each item once', () async {
      final backup = w.makeBackup();
      await w.register(backup);
      w.source.hold = Completer<void>();
      w.source.reached = Completer<void>();
      await backup.backUpNow();
      await w.source.reached!.future;

      backup.stop();
      final again = backup.backUpNow();
      w.source.hold!.complete();
      w.source.hold = null;
      expect(await again, PhotosBackUpNow.started);
      await ends(backup);

      expect(w.source.mostActive, 1, reason: 'the two runs never read at once');
      expect(w.filed(), ['a.jpg', 'b.jpg'], reason: 'each item once');
      expect(backup.busy, isFalse);
    });

    test(
      'a stop after the run ended is harmless and nothing resumes',
      () async {
        final backup = w.makeBackup();
        await w.register(backup);
        await backup.backUpNow();
        await ends(backup);
        final runs = w.source.enumerations;

        backup.stop();
        await Future<void>.delayed(const Duration(milliseconds: 50));

        expect(
          w.source.enumerations,
          runs,
          reason: 'nothing started by itself',
        );
        expect(backup.launcher.running, isFalse);
      },
    );
  });

  group('the account', () {
    test(
      'close stops the run, closes the ledger and refuses what follows',
      () async {
        final backup = w.makeBackup();
        await w.register(backup);
        w.source.hold = Completer<void>();
        w.source.reached = Completer<void>();
        await backup.backUpNow();
        await w.source.reached!.future;

        final closing = backup.close();
        w.source.hold!.complete();
        await closing;

        expect(backup.launcher.running, isFalse);
        await expectLater(
          backup.backUpNow(),
          throwsA(
            isA<FirstRunRefused>().having(
              (e) => e.reason,
              'reason',
              FirstRunRefusal.closed,
            ),
          ),
        );
        final opened = w.source.opened.length;
        await Future<void>.delayed(const Duration(milliseconds: 50));
        expect(
          w.source.opened.length,
          opened,
          reason: 'the old run sent no more',
        );
      },
    );

    test('a session that is no longer current starts nothing', () async {
      final backup = w.makeBackup();
      await w.register(backup);
      w.current = false;

      await expectLater(
        backup.backUpNow(),
        throwsA(
          isA<FirstRunRefused>().having(
            (e) => e.reason,
            'reason',
            FirstRunRefusal.sessionEnded,
          ),
        ),
      );

      expect(w.source.opened, isEmpty);
      expect(w.filed(), isEmpty);
    });

    test('a session that ends during a run stops that run', () async {
      final backup = w.makeBackup();
      await w.register(backup);
      w.source.hold = Completer<void>();
      w.source.reached = Completer<void>();
      await backup.backUpNow();
      await w.source.reached!.future;

      w.current = false;
      await backup.close();
      w.source.hold!.complete();

      expect(backup.launcher.running, isFalse);
      expect(
        w.filed(),
        isEmpty,
        reason: 'nothing was sent after the account ended',
      );
    });
  });

  group('space', () {
    setUp(() async {
      // Nothing is on the server yet: the items must be copied before they can be sent.
      await w.close();
      w = await BackupWorld.create(claimed: false);
    });

    test('space that cannot be read stops safely: nothing is sent or marked failed', () async {
      final backup = w.makeBackup();
      await w.register(backup);
      w.space.free = null;

      await backup.backUpNow();
      final ended = await ends(backup);

      expect(ended.stopReason, 'waiting-for-space');
      expect((ended.uploaded, ended.failed), (0, 0));
      expect(w.filed(), isEmpty);
      expect(w.uploads.uploadCount, 0);
      expect(w.space.reads, greaterThan(0));
    });

    test('too little space stops safely and the next press finds the items waiting', () async {
      final backup = w.makeBackup();
      await w.register(backup);
      w.space.free = 1;

      await backup.backUpNow();
      final ended = await ends(backup);

      expect(ended.stopReason, 'waiting-for-space');
      expect((ended.uploaded, ended.failed), (0, 0));
      expect(w.filed(), isEmpty);

      w.space.free = 100 << 30;
      await backup.backUpNow();
      final later = await ends(backup);

      expect(later.stopReason, isNull);
      expect(later.uploaded, 2);
      expect(w.filed(), ['a.jpg', 'b.jpg']);
      expect(w.uploads.uploadCount, 2, reason: 'each item uploaded once');
    });
  });
}
