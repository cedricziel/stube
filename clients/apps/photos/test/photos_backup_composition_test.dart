// One account's backup on this phone, composed for production (mobile-apps 17.1, foreground
// backup): "Back up now" over the real registrar, run start, launcher and ledger, with a
// synthetic library, a real ledger file in a temporary folder and the Files and upload fakes.
// Nothing here touches a platform, a prompt, a device or a real photo.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/automatic_backup.dart';
import 'package:photos/backup/background_tasks.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/backup_run_start.dart';
import 'package:photos/backup/existing_device_folders.dart';
import 'package:photos/backup/first_run_launcher.dart';
import 'package:photos/backup/foreground_run.dart';
import 'package:photos/backup/ledger_file.dart';
import 'package:photos/backup/ledger_upload_state_store.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/native_uploads.dart';
import 'package:photos/backup/overdue_backup.dart';
import 'package:photos/backup/pending_continue.dart';
import 'package:photos/backup/phone_albums.dart';
import 'package:photos/backup/run_keeper.dart';
import 'package:photos/photos_backup_composition.dart';
import 'package:photos/photos_backup_onboarding.dart';
import 'package:photos/photos_backup_settings_page.dart';
import 'package:photos/photos_backup_setup_form.dart';

import 'backup/support/fake_native_uploads.dart';
import 'support/backup_world.dart';

/// The phone's hold on a run (a foreground service, or on an iPhone a continued processing task),
/// which counts what it was asked.
final class _CountingKeeper implements RunKeeper {
  var holds = 0;
  var releases = 0;

  @override
  Future<bool> hold() async {
    holds++;
    return true;
  }

  @override
  Future<void> show({
    required int done,
    required int? total,
    int bytes = 0,
    int? bytesTotal,
    String? words,
    int? bar,
  }) async {}

  @override
  Future<void> release() async => releases++;

  @override
  set onLost(VoidCallback? callback) {}
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupWorld w;

  Future<RunEnded> ends(PhotosBackup backup) async {
    await backup.launcher.settled;
    return backup.launcher.state.result! as RunEnded;
  }

  setUp(() async => w = await BackupWorld.create());
  tearDown(() => w.close());

  group('the choice to keep backing up automatically, at setup', () {
    const channel = MethodChannel(BackgroundTasks.channelName);
    late List<String> asked;
    Object? failure;
    late Directory chunks;

    setUp(() {
      TestWidgetsFlutterBinding.ensureInitialized();
      asked = [];
      failure = null;
      chunks = Directory('${w.dir.path}/chunks')..createSync();
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (call) async {
            asked.add(call.method);
            if (failure != null) throw failure!;
            return null;
          });
    });
    tearDown(() {
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, null);
    });

    PhotosBackup offering() => w.makeBackup(
      offerAutomatic: true,
      nativeUploads: FakeNativeUploads(chunks),
      tasks: BackgroundTasks(),
    );

    Future<bool> isOn(PhotosBackup backup) =>
        backup.automatic!.switchFile.isOn();

    group('items sent and not confirmed yet', () {
      late BackupLedger ledger;
      late FakeNativeUploads uploads;
      late String key;

      setUp(() async {
        key = nativeAccountKey(w.scope);
        ledger = await BackupLedger.open(NativeDatabase.memory(), w.scope);
        await ledger.registerDevice(
          id: 'dev-1',
          owner: w.scope,
          household: 'h1',
          name: 'iPhone',
          createdAt: DateTime.utc(2026, 3, 1),
        );
        await ledger.recordScan('dev-1', [
          for (final id in ['A', 'B'])
            ScannedResource(
              localId: id,
              resource: 'photo',
              modifiedAt: DateTime.utc(2026, 3, 1),
              takenAt: DateTime.utc(2026, 3, 1),
            ),
        ]);
        for (final id in ['A', 'B']) {
          final asset = AssetKey(
            deviceId: 'dev-1',
            localId: id,
            resource: 'photo',
          );
          await ledger.markHashing(asset);
          await ledger.recordHash(asset, blake3: id * 64, size: 10);
        }
        uploads = FakeNativeUploads(chunks);
      });
      tearDown(() => ledger.close());

      Future<void> chunk(
        String id, {
        required int offset,
        required int length,
        NativeChunkResult? result,
      }) async {
        File('${chunks.path}/$id-$offset')
            .writeAsBytesSync(List.filled(length, 1));
        await uploads.submit(
          key,
          NativeTransferPolicy.wifiOnly,
          id: '$id-$offset',
          itemKey: ItemKeyCodec.encode(id, 'photo'),
          file: '$id-$offset',
          url: 'https://home.example.org/api/v1/uploads/$id',
          offset: offset,
          length: length,
          headers: const {},
          authorization: 'Bearer t',
        );
        if (result != null) await uploads.finish(uploads.chunks.last, result);
      }

      PhotosBackup backup() => w.makeBackup(
        offerAutomatic: true,
        nativeUploads: uploads,
        tasks: BackgroundTasks(),
      );

      test('counts an item whose last chunk the server accepted', () async {
        await chunk(
          'A',
          offset: 0,
          length: 10,
          result: const NativeAccepted(10),
        );

        expect(await backup().sentConfirming(ledger, 'dev-1'), 1);
      });

      test('does not count an item that still has bytes to go, or a chunk '
          'that runs or failed', () async {
        await chunk('A', offset: 0, length: 4, result: const NativeAccepted(4));
        await chunk('B', offset: 0, length: 10);

        expect(await backup().sentConfirming(ledger, 'dev-1'), 0);

        await uploads.finish(uploads.chunks.last, const NativeNetwork(-1009));
        expect(await backup().sentConfirming(ledger, 'dev-1'), 0);
      });

      test(
        'counts nothing, not an error, when the journal cannot be read',
        () async {
          uploads.failing['list'] = StateError('no channel');

          expect(await backup().sentConfirming(ledger, 'dev-1'), 0);
        },
      );

      test('is null where the system has no uploader', () async {
        expect(await w.makeBackup().sentConfirming(ledger, 'dev-1'), isNull);
      });
    });

    test('is named by the ports only when it is offered', () {
      expect(offering().ports.automaticPhone, isNotNull);
      expect(w.makeBackup().ports.automaticPhone, isNull);
    });

    test('the button that sets the backup up turns it on and asks the system '
        'for the next runs', () async {
      final backup = offering();

      await w.register(backup);

      expect(await isOn(backup), isTrue);
      expect(asked, contains('schedule'));
    });

    test('a person who turned it off at setup keeps it off', () async {
      final backup = offering();

      await w.register(backup, automatic: false);

      expect(await isOn(backup), isFalse);
      expect(asked, isNot(contains('schedule')));
    });

    for (final saved in <bool>[false, true]) {
      test('a setup that asked nothing leaves a choice saved as '
          '${saved ? 'on' : 'off'} as it is', () async {
        final backup = offering();
        await backup.automatic!.switchFile.write(on: saved);

        await w.register(backup, automatic: null);

        expect(await isOn(backup), saved);
        expect(await backup.automatic!.switchFile.saved(), saved);
        expect(asked, isNot(contains('schedule')));
      });
    }

    test(
      'the saved setup is asked what the person chose, not the default',
      () async {
        final backup = offering();
        final pending = backup.ports.continuing!.pending!;
        expect(await pending.automaticChoice!(), isNull);

        await backup.automatic!.switchFile.write(on: false);

        expect(await pending.automaticChoice!(), isFalse);
      },
    );

    test('what was saved is told apart from nothing saved', () async {
      final backup = offering();
      expect(await backup.automatic!.switchFile.saved(), isNull);

      await backup.automatic!.switchFile.write(on: false);

      expect(await backup.automatic!.switchFile.saved(), isFalse);
    });

    test('a system that cannot be reached does not undo the setup', () async {
      failure = PlatformException(code: 'unavailable');
      final backup = offering();

      await w.register(backup);

      expect(await isOn(backup), isTrue, reason: 'the choice is saved anyway');
      final setup = await readBackupSetup(
        w.directories.durableFor(backupWorldOrigin, backupWorldAccount),
        w.scope,
      );
      expect(setup?.state, BackupSetupState.complete);
    });

    test('where it is not offered nothing is written or asked', () async {
      final backup = w.makeBackup(tasks: BackgroundTasks());

      await w.register(backup);

      expect(asked, isEmpty);
      expect(
        await AutomaticBackupSwitch(
          w.directories.durableFor(backupWorldOrigin, backupWorldAccount),
          w.scope,
        ).isOn(),
        isFalse,
      );
    });
  });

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

  Directory durableOfAccount() => w.directories.durableFor(
    w.session.record.server,
    w.session.record.accountId,
  );

  Future<(PhotosBackup, PhotosBackupSettings)> setUpPhone({
    FakeNativeUploads? native,
    RunKeeper? keeper,
    bool offerAutomatic = false,
  }) async {
    final backup = w.makeBackup(
      keeper: keeper,
      nativeUploads: native,
      offerAutomatic: offerAutomatic,
    );
    await w.register(backup);
    final setup = (await readBackupSetup(durableOfAccount(), w.scope))!;
    final ledger = await openExistingBackupLedger(
      File('${durableOfAccount().path}/$backupLedgerFileName'),
      w.scope,
    );
    addTearDown(ledger.close);
    return (backup, backup.settings(ledger, setup.deviceId)!);
  }

  test('the settings name the albums backup fills that are shared', () async {
    const camera = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d1';
    const trips = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d2';
    const other = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d3';
    final (_, settings) = await setUpPhone();
    File('${durableOfAccount().path}/phone-albums.json').writeAsStringSync(
      jsonEncode({
        'version': 1,
        'albums': {
          for (final (phone, album) in [('camera', camera), ('trips', trips)])
            phone: {
              'key': phone,
              'title': phone,
              'album': album,
              'gone': false,
              'added': <String>[],
              'assets': <String>[],
            },
        },
      }),
    );
    await PhoneAlbumRecord.of(durableOfAccount()).setEnabled(on: true);
    // With all photos, the albums the phone lists are the ones filled.
    w.source.members = {'camera': const {}, 'trips': const {}};
    w.routes = (url) => switch (url.path) {
      '/api/photos/v1/albums' => {
        'items': [
          for (final (id, title, shared) in [
            (camera, 'Camera', true),
            (trips, 'Trips', false),
            // Shared, but not one this phone fills.
            (other, 'Old', true),
          ])
            {'id': id, 'title': title, 'role': 'owner', 'shared': shared},
        ],
        'next_cursor': null,
      },
      '/api/v1/shares' => {
        'items': [
          {
            'id': 's1',
            'object': {
              'id': url.queryParameters['object'],
              'type': 'photos/album',
              'title': 'Camera',
              'icon': 'album',
              'updated_at': '2026-01-01T00:00:00Z',
              'deep_link': '/photos/albums/x',
            },
            'subject':
                'stube:core:household:00000000-0000-7000-8000-0000000000ff',
            'role': 'viewer',
            'created_at': '2026-01-01T00:00:00Z',
          },
        ],
        'next_cursor': null,
      },
      _ => null,
    };

    const camera1 = (title: 'Camera', people: 1, household: true);
    expect(await settings.sharedWith!(), [camera1]);
    // All photos fills it already, so nothing is new.
    expect(await settings.newlyShared!({'camera'}, const {}), isEmpty);

    await settings.saveAlbums({'trips'}, const {});

    expect(await settings.newlyShared!({'trips', 'camera'}, const {}), [
      camera1,
    ]);
    expect(await settings.newlyShared!(null, const {}), [camera1]);
    w.routes = (url) => throw StateError('offline');
    // Nothing shared can be newly filled, so nothing needs asking.
    expect(await settings.newlyShared!({'trips'}, const {}), isEmpty);
    await expectLater(settings.newlyShared!(null, const {}), throwsA(anything));
  });

  Future<void> automaticOn() =>
      AutomaticBackupSwitch(durableOfAccount(), w.scope).write(on: true);

  /// A native fake that holds one chunk of the item [localId].
  Future<FakeNativeUploads> holding(String localId) async {
    final native = FakeNativeUploads(
      Directory('${w.dir.path}/chunks')..createSync(),
    );
    File('${native.root.path}/chunk').writeAsBytesSync([1]);
    await native.submit(
      nativeAccountKey(w.scope),
      NativeTransferPolicy.forResource(const BackupPolicy(), 'photo'),
      id: 'chunk',
      itemKey: ItemKeyCodec.encode(localId, 'photo'),
      file: 'chunk',
      url: 'https://home.example/upload',
      offset: 0,
      length: 1,
      headers: const {},
      authorization: 'Bearer test',
    );
    return native;
  }

  /// Holds the run in its first read until the returned function lets it go.
  Future<void Function()> holdRun(PhotosBackup backup) async {
    final hold = w.source.hold = Completer<void>();
    w.source.reached = Completer<void>();
    await backup.backUpNow();
    await w.source.reached!.future;
    return () {
      w.source.hold = null;
      hold.complete();
    };
  }

  test('a new album choice stops held chunks of dropped items', () async {
    final native = await holding('b');
    final (_, settings) = await setUpPhone(native: native);
    w.source.members = {
      'camera': {'a'},
    };
    await automaticOn();

    await settings.save(const PhotosBackupChoices(albums: {'camera'}));

    expect((await settings.read()).albums, {'camera'});
    expect(
      (await native.list(nativeAccountKey(w.scope))).where((c) => c.running),
      isEmpty,
    );
  });

  test('a changed network rule applies to what the system holds', () async {
    final native = await holding('a');
    final (_, settings) = await setUpPhone(native: native);
    await automaticOn();
    final key = nativeAccountKey(w.scope);
    expect(await native.list(key), isNotEmpty);

    await settings.save(
      const PhotosBackupChoices(cellular: CellularUse.photos),
    );

    // Handled at the save, not at the next scheduled run.
    expect((await native.list(key)).where((c) => c.running), isEmpty);
  });

  test('a_refused_schedule_does_not_leave_uploads_running', () async {
    final (backup, settings) = await setUpPhone(offerAutomatic: true);
    await automaticOn();
    const channel = MethodChannel('test/background_tasks');
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(
      channel,
      (_) async => throw PlatformException(code: 'no'),
    );
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));

    final settled = await settings.save(
      const PhotosBackupChoices(onlyWhileCharging: true),
    );

    expect(settled, isTrue);
    expect(backup.automatic!.scheduleFailure.value, ScheduleFailure.schedule);
    expect((await settings.read()).onlyWhileCharging, isTrue);
  });

  test('leaving_videos_out_is_saved_and_can_be_undone', () async {
    final (backup, settings) = await setUpPhone();
    expect((await settings.read()).includeVideos, isTrue);

    await settings.save(const PhotosBackupChoices(includeVideos: false));

    expect((await settings.read()).includeVideos, isFalse);
    expect((await backup.range())!.videosLeftOut, isTrue);

    await settings.save(const PhotosBackupChoices());

    expect((await backup.range())!.videosLeftOut, isFalse);
  });

  test('a_rule_change_leaves_an_unreadable_album_choice_as_it_is', () async {
    final (_, settings) = await setUpPhone();
    final record = PhoneAlbumRecord.of(
      w.directories.durableFor(backupWorldOrigin, backupWorldAccount),
    );
    // Neither on nor off.
    await File('${record.file.path}.choice').writeAsString('?');

    await settings.saveRules(
      cellular: CellularUse.never,
      onlyWhileCharging: true,
      includeVideos: true,
    );

    expect((await settings.read()).onlyWhileCharging, isTrue);
    await expectLater(record.choice(), throwsA(isA<PhoneAlbumsUnreadable>()));
  });

  test('changed_network_rule_applies_to_the_next_request', () async {
    final (backup, settings) = await setUpPhone();
    w.link = NetworkLink.cellular;
    await automaticOn();
    await backup.backUpNow();
    expect((await ends(backup)).stopReason, 'waiting-for-wifi');
    expect(w.filed(), isEmpty);

    await settings.save(
      const PhotosBackupChoices(
        cellular: CellularUse.photos,
        onlyWhileCharging: true,
      ),
    );
    expect(w.scheduled.last.method, 'schedule');
    expect(w.scheduled.last.arguments, {
      'requiresExternalPower': true,
      'wifiOnly': false,
    });
    w.charging = true;
    await backup.backUpNow();
    await ends(backup);

    expect(w.filed(), ['a.jpg', 'b.jpg']);
  });

  test('a rule changed during a run ends it and a new one goes on', () async {
    final (backup, settings) = await setUpPhone();
    final release = await holdRun(backup);
    final opened = w.source.opened.length;

    final saved = settings.save(
      const PhotosBackupChoices(cellular: CellularUse.photos),
    );
    release();
    await saved;
    await ends(backup);

    expect(w.source.opened.length, greaterThan(opened));
    expect(w.filed(), ['a.jpg', 'b.jpg']);
  });

  test('turn_off_stops_the_run_and_schedules', () async {
    final (backup, settings) = await setUpPhone();
    await automaticOn();
    final release = await holdRun(backup);

    final off = settings.turnOff();
    release();
    await off;

    expect(backup.busy, isFalse);
    // The stop, or the run reading "off" between two items: whichever comes first.
    expect(
      (await ends(backup)).stopReason,
      anyOf('cancelled', 'choice-changed'),
    );
    expect(backup.endedByTurnOff, isTrue);
    expect(w.filed(), isEmpty);
    expect(w.scheduled.last.method, 'cancel');
    expect(
      await AutomaticBackupSwitch(durableOfAccount(), w.scope).isOn(),
      isFalse,
    );
    await expectLater(
      backup.backUpNow(),
      throwsA(
        isA<BackupRunRefused>().having(
          (e) => e.refusal,
          'refusal',
          BackupRunRefusal.turnedOff,
        ),
      ),
    );
  });

  test('turn_off_ends_the_run_the_phone_holds_and_lets_it_go', () async {
    final keeper = _CountingKeeper();
    final (backup, settings) = await setUpPhone(keeper: keeper);
    final release = await holdRun(backup);
    expect(keeper.holds, 1, reason: 'the run is held by the phone');
    expect(keeper.releases, 0);

    final off = settings.turnOff();
    release();
    await off;
    await ends(backup);
    await pumpEventQueue();

    expect(backup.busy, isFalse);
    expect(
      keeper.releases,
      1,
      reason: 'the continued task ends and its request is taken back',
    );
  });

  test('turn_on_continues_the_same_folder', () async {
    final (backup, settings) = await setUpPhone();
    await backup.backUpNow();
    await ends(backup);
    final before = (await readBackupSetup(durableOfAccount(), w.scope))!;
    final opened = w.source.opened.length;

    await settings.turnOff();
    await settings.turnOn();
    await backup.backUpNow();
    await ends(backup);

    final after = (await readBackupSetup(durableOfAccount(), w.scope))!;
    expect(after.matches(before), isTrue);
    expect(w.filed(), ['a.jpg', 'b.jpg'], reason: 'nothing sent twice');
    expect(w.source.opened.length, opened);
  });

  test('turning backup on brings automatic backup back', () async {
    final (_, settings) = await setUpPhone();
    await automaticOn();
    final automatic = AutomaticBackupSwitch(durableOfAccount(), w.scope);

    await settings.turnOff();
    expect(await automatic.isOn(), isFalse);
    // A second press while off keeps what was on before the first.
    await settings.turnOff();
    await settings.turnOn();

    expect(await automatic.isOn(), isTrue);
    expect(w.scheduled.last.method, 'schedule');
  });

  test('turning backup off and on again brings back the automatic backup chosen at setup', () async {
    final (_, settings) = await setUpPhone(offerAutomatic: true);
    final automatic = AutomaticBackupSwitch(durableOfAccount(), w.scope);
    expect(await automatic.isOn(), isTrue, reason: 'chosen in the setup');

    await settings.turnOff();
    expect(await automatic.isOn(), isFalse);
    w.scheduled.clear();
    await settings.turnOn();

    expect(await automatic.isOn(), isTrue);
    expect(w.scheduled.map((call) => call.method), contains('schedule'));
  });

  test('turning backup on leaves an automatic backup that was off', () async {
    final (_, settings) = await setUpPhone();

    await settings.turnOff();
    await settings.turnOn();

    expect(
      await AutomaticBackupSwitch(durableOfAccount(), w.scope).isOn(),
      isFalse,
    );
  });

  test('a backup that is off is never called overdue', () async {
    final (_, settings) = await setUpPhone();
    await automaticOn();
    Future<OverdueBackup?> overdue() => readOverdueBackup(
      durable: durableOfAccount(),
      scope: w.scope,
      openLedger: openExistingBackupLedger,
      now: DateTime.now().add(const Duration(hours: 48)),
    );
    expect(await overdue(), isNotNull);

    await settings.turnOff();

    expect(await overdue(), isNull);
  });

  test('rules changed during a run apply from its next item', () async {
    final (backup, settings) = await setUpPhone();
    await settings.save(
      const PhotosBackupChoices(cellular: CellularUse.photos),
    );
    w.link = NetworkLink.cellular;
    final release = await holdRun(backup);

    // Saved from elsewhere: nothing stops the run, it reads the rules itself.
    await writeBackupRules(
      durableOfAccount(),
      w.scope,
      cellular: CellularUse.never,
      onlyWhileCharging: false,
    );
    release();

    expect((await ends(backup)).stopReason, 'waiting-for-wifi');
    expect(w.filed(), isEmpty);
  });

  test('an album added in the settings sends its older photos', () async {
    final (backup, settings) = await setUpPhone();
    w.source.members = {
      'camera': {'a'},
      'trips': {'b'},
    };
    // A run of everything looks at b and does not get its bytes.
    w.source.unreadable.add('b');
    await backup.backUpNow();
    await ends(backup);
    expect(w.filed(), ['a.jpg']);
    await settings.save(const PhotosBackupChoices(albums: {'camera'}));
    w.source.unreadable.clear();
    await backup.backUpNow();
    await ends(backup);
    expect(w.filed(), ['a.jpg'], reason: 'b is not chosen');

    await settings.save(const PhotosBackupChoices(albums: {'camera', 'trips'}));
    await backup.backUpNow();
    await ends(backup);

    expect(w.filed(), ['a.jpg', 'b.jpg']);
  });

  test('the selected albums appear in Stube after a backup', () async {
    final (backup, settings) = await setUpPhone();
    w.source.members = {
      'camera': {'a'},
      'trips': {'b'},
    };
    await settings.save(const PhotosBackupChoices(albums: {'camera'}));
    expect((await settings.read()).phoneAlbums, isNull, reason: 'the default');

    await backup.backUpNow();
    await ends(backup);

    expect(w.albums, {
      'camera': {BackupWorld.assetOf(backupWorldHash('a'))},
    });
  });

  test('counting_settles_a_deleted_item_only_with_the_whole_library', () async {
    final (backup, _) = await setUpPhone();
    final own = w.source.items;
    w.source
      ..items = [...own, backupWorldPhoto('broken')]
      ..unreadable.add('broken');
    await backup.backUpNow();
    await ends(backup);
    final setup = (await readBackupSetup(durableOfAccount(), w.scope))!;
    final ledger = await openExistingBackupLedger(
      File('${durableOfAccount().path}/$backupLedgerFileName'),
      w.scope,
    );
    addTearDown(ledger.close);
    Future<int> waiting() async =>
        (await ledger.unfinishedRows(setup.deviceId)).length;
    Future<void> count({bool Function()? cancelled}) =>
        backup.notRecorded(ledger, setup.deviceId, cancelled: cancelled);
    await count();
    expect(await waiting(), 1, reason: 'it is still there');

    w.source.items = own;
    await count(cancelled: () => true);
    w.source.level = LibraryAccess.limited;
    await count();
    expect(await waiting(), 1);

    w.source.level = LibraryAccess.full;
    await count();
    expect(await waiting(), 0);
  });

  test('an_item_that_waits_does_not_keep_others_out_of_albums', () async {
    final (backup, settings) = await setUpPhone();
    w.source.items = [...w.source.items, backupWorldPhoto('stuck')];
    w.source.members = {
      'camera': {'a', 'stuck'},
    };
    w.source.unreadable.add('stuck');
    await settings.save(const PhotosBackupChoices(albums: {'camera'}));

    await backup.backUpNow();
    final ended = await ends(backup);

    expect(ended.stopReason, 'waiting-for-original');
    expect(w.albums, {
      'camera': {BackupWorld.assetOf(backupWorldHash('a'))},
    });
  });

  test('a switched off setting is kept and makes no album', () async {
    final (backup, settings) = await setUpPhone();
    w.source.members = {
      'camera': {'a'},
    };
    await settings.save(
      const PhotosBackupChoices(albums: {'camera'}, phoneAlbums: false),
    );
    expect((await settings.read()).phoneAlbums, isFalse);

    await backup.backUpNow();
    await ends(backup);

    expect(w.filed(), ['a.jpg']);
    expect(w.albums, isEmpty);
  });

  test('albums that cannot be made leave the backup as it went', () async {
    final (backup, settings) = await setUpPhone();
    w.source.members = {
      'camera': {'a'},
    };
    w.albumsFail = true;
    await settings.save(const PhotosBackupChoices(albums: {'camera'}));

    await backup.backUpNow();
    final ended = await ends(backup);

    expect((ended.uploaded, ended.failed, ended.stopReason), (1, 0, null));
    expect(w.albums, isEmpty);
  });

  Future<void> waitsAsked(int n) async {
    while (w.slept.length < n) {
      await Future<void>.delayed(const Duration(milliseconds: 10));
    }
  }

  test(
    'a photo the server had not processed reaches its album after the run',
    () async {
      final (backup, settings) = await setUpPhone();
      w.source.members = {
        'camera': {'a'},
      };
      await settings.save(const PhotosBackupChoices(albums: {'camera'}));
      w.unprocessed = 1;
      w.sleepGate = Completer<void>();

      await backup.backUpNow();
      await ends(backup);
      // The run is reported finished while the second look still waits.
      await waitsAsked(1);
      expect(backup.busy, isFalse);
      expect(w.albums, isEmpty);

      w.sleepGate!.complete();
      while (w.albums['camera']?.isEmpty ?? true) {
        await Future<void>.delayed(const Duration(milliseconds: 10));
      }
    },
  );

  test('what an earlier run sent costs a later one no wait', () async {
    final (backup, settings) = await setUpPhone();
    w.source.members = {
      'camera': {'a'},
    };
    await settings.save(const PhotosBackupChoices(albums: {'camera'}));
    w.unprocessed = 100;
    await backup.backUpNow();
    await ends(backup);
    await waitsAsked(3);
    w.slept.clear();

    await backup.backUpNow();
    await ends(backup);
    await Future<void>.delayed(const Duration(milliseconds: 100));

    expect(w.slept, isEmpty);
  });

  test('a press while it waits runs at once', () async {
    final (backup, settings) = await setUpPhone();
    w.source.members = {
      'camera': {'a'},
    };
    await settings.save(const PhotosBackupChoices(albums: {'camera'}));
    w.unprocessed = 1;
    w.sleepGate = Completer<void>();
    await backup.backUpNow();
    await ends(backup);
    await waitsAsked(1);

    expect(await backup.backUpNow(), PhotosBackUpNow.started);
    await ends(backup);

    // The new run does the album itself.
    expect(w.albums['camera'], isNotEmpty);
  });

  test('stopped while waiting, nothing more is asked', () async {
    final (backup, settings) = await setUpPhone();
    w.source.members = {
      'camera': {'a'},
    };
    await settings.save(const PhotosBackupChoices(albums: {'camera'}));
    w.unprocessed = 1;
    w.sleepGate = Completer<void>();
    await backup.backUpNow();
    await ends(backup);
    await waitsAsked(1);

    backup.stop();
    w.sleepGate!.complete();
    await Future<void>.delayed(const Duration(milliseconds: 100));

    expect(w.albums, isEmpty);
  });

  test('turn_off_cancels_held_chunks', () async {
    final native = await holding('a');
    final (_, settings) = await setUpPhone(native: native);
    await automaticOn();

    await settings.turnOff();

    expect(await native.list(nativeAccountKey(w.scope)), isEmpty);
  });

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

  group('the app goes to the background before a launch has started', () {
    Matcher cancelled() => throwsA(
      isA<FirstRunRefused>().having(
        (e) => e.reason,
        'reason',
        FirstRunRefusal.cancelled,
      ),
    );

    Future<void> idle() =>
        Future<void>.delayed(const Duration(milliseconds: 20));

    test('a press held at the access read starts nothing when released after '
        'stop, and a deliberate press then does', () async {
      final backup = w.makeBackup();
      await w.register(backup);
      w.source.accessGate = Completer<void>();
      final press = backup.backUpNow();
      final refused = expectLater(press, cancelled());
      await idle();

      backup.stop();
      w.source.accessGate!.complete();
      await refused;

      expect(w.source.opened, isEmpty);
      expect(w.source.enumerations, 0);
      expect(w.filed(), isEmpty);
      expect(backup.launcher.running, isFalse);
      expect(backup.busy, isFalse);

      w.source.accessGate = null;
      expect(await backup.backUpNow(), PhotosBackUpNow.started);
      await ends(backup);
      expect(w.filed(), ['a.jpg', 'b.jpg']);
    });

    test('a deliberate press queued behind a cancelled one is cancelled by '
        'the next stop too and starts no run', () async {
      final backup = w.makeBackup();
      await w.register(backup);
      w.source.accessGate = Completer<void>();
      final first = backup.backUpNow();
      final firstRefused = expectLater(first, cancelled());
      await idle();

      backup.stop();
      final queued = backup.backUpNow();
      final queuedRefused = expectLater(queued, cancelled());
      await idle();

      backup.stop();
      w.source.accessGate!.complete();
      await firstRefused;
      await queuedRefused;
      await idle();

      expect(w.source.opened, isEmpty);
      expect(w.source.enumerations, 0, reason: 'no run ever read the library');
      expect(backup.launcher.running, isFalse);
      expect(backup.busy, isFalse);
    });

    test('a press made after one stop is cancelled by the next stop and '
        'starts no second run', () async {
      final backup = w.makeBackup();
      await w.register(backup);
      w.source.hold = Completer<void>();
      w.source.reached = Completer<void>();
      await backup.backUpNow();
      await w.source.reached!.future;
      backup.stop();
      w.source.accessGate = Completer<void>();
      final second = backup.backUpNow();
      final refused = expectLater(second, cancelled());
      await idle();

      backup.stop();
      w.source.accessGate!.complete();
      w.source.hold!.complete();
      await refused;
      await backup.launcher.settled;

      expect(
        w.progress.map((p) => p.runId).toSet(),
        hasLength(1),
        reason: 'only the first run ever reported',
      );
      expect(backup.launcher.running, isFalse);
      expect(backup.busy, isFalse);
    });

    test('a registration that finishes after stop does not start the first '
        'run, keeps the setup, and a deliberate retry starts it', () async {
      final backup = w.makeBackup();
      final access = await backup.ports.readAccess(w.scope);
      final submission = BackupOnboardingSubmission(
        scope: w.scope,
        choice: const BackupSetupChoice(
          deviceName: 'Synthetic phone',
          policy: BackupPolicy(),
          since: null,
        ),
        access: access,
      );
      final held = Completer<void>();
      final reached = Completer<void>();
      w.files.before = (request) async {
        if (request.method == 'POST' &&
            request.path == '/api/files/v1/folders' &&
            !reached.isCompleted) {
          reached.complete();
          await held.future;
        }
      };
      final registering = backup.ports.registerDevice(submission);
      await reached.future;

      backup.stop();
      held.complete();
      await registering;
      await expectLater(backup.ports.startFirstRun(submission), cancelled());

      expect(w.source.opened, isEmpty);
      expect(w.filed(), isEmpty);
      expect(backup.launcher.running, isFalse);
      final setup = await readBackupSetup(
        w.directories.durableFor(backupWorldOrigin, backupWorldAccount),
        w.scope,
      );
      expect(setup?.state, BackupSetupState.complete);

      await backup.ports.startFirstRun(submission);
      await ends(backup);
      expect(w.filed(), ['a.jpg', 'b.jpg']);
    });

    test(
      'a first run held at its last access look is refused when the app '
      'went to the background meanwhile, and a deliberate retry starts it',
      () async {
        final backup = w.makeBackup();
        final access = await backup.ports.readAccess(w.scope);
        final submission = BackupOnboardingSubmission(
          scope: w.scope,
          choice: const BackupSetupChoice(
            deviceName: 'Synthetic phone',
            policy: BackupPolicy(),
            since: null,
          ),
          access: access,
        );
        await backup.ports.registerDevice(submission);
        w.source.accessGate = Completer<void>();
        final starting = backup.ports.startFirstRun(submission);
        final refused = expectLater(starting, cancelled());
        await idle();

        backup.stop();
        w.source.accessGate!.complete();
        await refused;

        expect(w.source.opened, isEmpty);
        expect(backup.launcher.running, isFalse);
        final setup = await readBackupSetup(
          w.directories.durableFor(backupWorldOrigin, backupWorldAccount),
          w.scope,
        );
        expect(setup?.state, BackupSetupState.complete);

        w.source.accessGate = null;
        await backup.ports.startFirstRun(submission);
        await ends(backup);
        expect(w.filed(), ['a.jpg', 'b.jpg']);
      },
    );

    test('a Continue held at its last access look is refused when the app '
        'went to the background meanwhile, and stays pending', () async {
      final backup = w.makeBackup();
      final photos = w.files.addFolder('Photos', parent: w.files.root.id);
      final node = w.files.addFolder('Anna', parent: photos.id);
      final access = await backup.ports.readAccess(w.scope);
      final submission = BackupContinueSubmission(
        scope: w.scope,
        folder: ExistingDeviceFolder(id: node.id, name: node.name),
        choice: BackupSetupChoice(
          deviceName: node.name,
          policy: const BackupPolicy(),
          since: null,
        ),
        access: access,
      );
      final continuing = backup.ports.continuing!;
      await continuing.prepareContinue(submission);
      w.source.accessGate = Completer<void>();
      final starting = continuing.startContinue!(submission);
      final refused = expectLater(starting, cancelled());
      await idle();

      backup.stop();
      w.source.accessGate!.complete();
      await refused;

      expect(w.source.opened, isEmpty);
      expect(backup.launcher.running, isFalse);
      expect(await backup.pendingContinue(), isA<PendingContinueFound>());

      w.source.accessGate = null;
      await continuing.startContinue!(submission);
      await backup.launcher.settled;
      expect(backup.launcher.state.phase, FirstRunPhase.ended);
    });

    test('a Continue that is bound after stop is not started, stays '
        'pending, and a deliberate retry starts it', () async {
      final backup = w.makeBackup();
      final photos = w.files.addFolder('Photos', parent: w.files.root.id);
      final node = w.files.addFolder('Anna', parent: photos.id);
      final access = await backup.ports.readAccess(w.scope);
      final submission = BackupContinueSubmission(
        scope: w.scope,
        folder: ExistingDeviceFolder(id: node.id, name: node.name),
        choice: BackupSetupChoice(
          deviceName: node.name,
          policy: const BackupPolicy(),
          since: null,
        ),
        access: access,
      );
      final continuing = backup.ports.continuing!;
      final held = Completer<void>();
      final reached = Completer<void>();
      w.files.before = (request) async {
        if (!reached.isCompleted) {
          reached.complete();
          await held.future;
        }
      };
      final preparing = continuing.prepareContinue(submission);
      await reached.future;

      backup.stop();
      held.complete();
      await preparing;
      await expectLater(continuing.startContinue!(submission), cancelled());

      expect(w.source.opened, isEmpty);
      expect(backup.launcher.running, isFalse);
      final pending = await backup.pendingContinue();
      expect(pending, isA<PendingContinueFound>(), reason: 'recoverable');

      await continuing.startContinue!(submission);
      await backup.launcher.settled;
      expect(backup.launcher.state.phase, FirstRunPhase.ended);
    });
  });
}
