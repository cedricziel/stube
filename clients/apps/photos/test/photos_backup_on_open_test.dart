// What opening the app backs up on an iPhone: the run an automatic backup makes, in the open
// app, over the composed backup with a synthetic library and the Files and upload fakes.

import 'dart:async';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/background_backup.dart';
import 'package:photos/backup/automatic_backup.dart';
import 'package:photos/backup/background_tasks.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/foreground_run.dart';
import 'package:photos/backup/native_uploads.dart';
import 'package:photos/photos_backup_composition.dart';

import 'backup/support/fake_native_uploads.dart';
import 'support/backup_world.dart';

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupWorld w;

  setUp(() async => w = await BackupWorld.create(claimed: false));
  tearDown(() => w.close());

  Future<void> automatic({required bool on}) => AutomaticBackupSwitch(
    w.directories.durableFor(
      w.session.record.server,
      w.session.record.accountId,
    ),
    w.scope,
  ).write(on: on);

  Future<PhotosBackup> setUpPhone({
    bool on = true,
    FakeNativeUploads? native,
  }) async {
    final backup = w.makeBackup(
      offerAutomatic: true,
      tasks: BackgroundTasks(),
      nativeUploads: native,
    );
    await w.register(backup);
    await automatic(on: on);
    return backup;
  }

  /// Holds the run that opening starts in its read of the library.
  Future<(Future<void>, void Function())> held(PhotosBackup backup) async {
    final hold = w.source.hold = Completer<void>();
    w.source.reached = Completer<void>();
    final run = backup.backUpOnOpen();
    await w.source.reached!.future;
    return (
      run,
      () {
        w.source.hold = null;
        hold.complete();
      },
    );
  }

  test('opening sends what is new with automatic backup on', () async {
    final backup = await setUpPhone();

    await backup.backUpOnOpen();

    expect(w.uploads.uploadCount, 2);
  });

  test('automatic backup that is off stays off', () async {
    final backup = await setUpPhone(on: false);
    final read = w.source.enumerations;

    await backup.backUpOnOpen();

    expect(w.source.enumerations, read);
    expect(w.uploads.uploadCount, 0);
  });

  test('a phone whose backup is not set up starts nothing', () async {
    final backup = w.makeBackup(offerAutomatic: true, tasks: BackgroundTasks());
    await automatic(on: true);

    await backup.backUpOnOpen();

    expect(w.source.enumerations, 0);
    expect(w.uploads.uploadCount, 0);
  });

  test('a rule that holds a run back holds this one too', () async {
    final backup = await setUpPhone();
    w.link = NetworkLink.cellular;

    await backup.backUpOnOpen();

    expect(w.uploads.uploadCount, 0);
  });

  test('battery saver holds the run back', () async {
    final backup = await setUpPhone();
    w.batterySaver = true;

    await backup.backUpOnOpen();

    expect(w.uploads.uploadCount, 0);
  });

  test('it starts at most once a minute', () async {
    final backup = await setUpPhone();
    await backup.backUpOnOpen();
    final read = w.source.enumerations;
    w.source.items.add(backupWorldPhoto('c'));

    w.now = w.now.add(const Duration(seconds: 59));
    await backup.backUpOnOpen();
    expect(w.source.enumerations, read);

    w.now = w.now.add(const Duration(seconds: 1));
    await backup.backUpOnOpen();
    expect(w.source.enumerations, greaterThan(read));
  });

  test('none starts beside a run that goes', () async {
    final backup = await setUpPhone();
    final hold = w.source.hold = Completer<void>();
    w.source.reached = Completer<void>();
    await backup.backUpNow();
    await w.source.reached!.future;
    final read = w.source.enumerations;

    await backup.backUpOnOpen();

    expect(w.source.enumerations, read);
    w.source.hold = null;
    hold.complete();
    await backup.launcher.settled;
  });

  test('Back up now goes first', () async {
    final backup = await setUpPhone();
    final (run, release) = await held(backup);

    final pressed = backup.backUpNow();
    await Future<void>.delayed(const Duration(milliseconds: 100));
    release();

    expect(await pressed, PhotosBackUpNow.started);
    await run;
    await backup.launcher.settled;
    expect((backup.launcher.state.result! as RunEnded).stopReason, isNull);
    expect(w.source.mostActive, 1);
  });

  test('leaving the app ends the run', () async {
    final backup = await setUpPhone();
    final (run, release) = await held(backup);

    backup.stop();
    release();
    await run;

    expect(w.uploads.uploadCount, 0);
  });

  test('closing the backup ends the run', () async {
    final backup = await setUpPhone();
    final (run, release) = await held(backup);

    await backup.close();
    release();
    await run;

    expect(w.uploads.uploadCount, 0);
  });

  test('turning automatic backup off ends the run', () async {
    final backup = await setUpPhone();
    final (run, release) = await held(backup);

    await backup.automatic!.setAutomatic(on: false);
    release();
    await run;

    expect(w.uploads.uploadCount, 0);
  });

  group('with uploads in the system’s hands', () {
    late FakeNativeUploads native;

    // The system takes one chunk: the background run hands over one photo and
    // leaves the other.
    setUp(() {
      native = FakeNativeUploads(
        Directory('${w.dir.path}/chunks')..createSync(),
        maxChunks: 1,
      )..serverFor = w.network;
    });

    Future<PhotosBackup> handedOver() async {
      final backup = await setUpPhone(native: native);
      await runScheduledBackupFor(
        w.session,
        Directory('${w.dir.path}/app'),
        w.network,
        Completer<void>().future,
        HeadlessBackupParts(
          source: w.source,
          stagingSpace: w.space,
          nativeUploads: native,
          conditions: () async => const DeviceConditions(
            network: NetworkState(link: NetworkLink.wifi),
            charging: true,
          ),
          clock: () => w.now,
        ),
      );
      expect(native.running, 1);
      return backup;
    }

    test('opening and leaving never cancels what the system sends', () async {
      final backup = await handedOver();
      final held = native.chunks.single;

      await backup.backUpOnOpen();
      backup.stop();

      expect(native.quiesced, isEmpty);
      expect(native.acknowledged, 0);
      expect(native.chunks.single.id, held.id);
      expect(native.running, 1);
      expect(w.filed(), hasLength(1), reason: 'the other one is sent');
    });

    test('what the system has sent is added to Files', () async {
      final backup = await handedOver();
      final chunk = native.chunks.single;
      await native.finish(chunk, NativeAccepted(chunk.offset + chunk.length));

      await backup.backUpOnOpen();

      expect(w.filed(), ['a.jpg', 'b.jpg']);
    });
  });

  test('the run is reported while it goes', () async {
    final backup = await setUpPhone();
    final (run, release) = await held(backup);
    expect(backup.openRunning.value, isTrue);

    release();
    await run;

    expect(backup.openRunning.value, isFalse);
    expect(w.progress.last.isFinal, isTrue);
  });

  group('with nothing new', () {
    Future<PhotosBackup> backedUp() async {
      final backup = await setUpPhone();
      await backup.backUpOnOpen();
      w.now = w.now.add(const Duration(minutes: 2));
      return backup;
    }

    test('opening does not read the library', () async {
      final backup = await backedUp();
      final read = w.source.enumerations;

      await backup.backUpOnOpen();

      expect(w.source.enumerations, read);
      expect(backup.openRunning.value, isFalse);
    });

    test('a new photo is found', () async {
      final backup = await backedUp();
      w.source.items.add(backupWorldPhoto('c'));

      await backup.backUpOnOpen();

      expect(w.filed(), ['a.jpg', 'b.jpg', 'c.jpg']);
    });

    test('a changed choice is followed', () async {
      final backup = await backedUp();
      final read = w.source.enumerations;
      await writeBackupRules(
        w.directories.durableFor(
          w.session.record.server,
          w.session.record.accountId,
        ),
        w.scope,
        cellular: CellularUse.never,
        onlyWhileCharging: false,
        includeVideos: false,
      );

      await backup.backUpOnOpen();

      expect(w.source.enumerations, greaterThan(read));
    });

    test('half a day later the library is read again', () async {
      final backup = await backedUp();
      final read = w.source.enumerations;
      w.now = w.now.add(const Duration(hours: 12));

      await backup.backUpOnOpen();

      expect(w.source.enumerations, greaterThan(read));
    });

    test('a run that was held does not count as done', () async {
      final backup = await setUpPhone();
      w.link = NetworkLink.cellular;
      await backup.backUpOnOpen();
      w.link = NetworkLink.wifi;
      w.now = w.now.add(const Duration(minutes: 2));

      await backup.backUpOnOpen();

      expect(w.uploads.uploadCount, 2);
    });
  });
}
