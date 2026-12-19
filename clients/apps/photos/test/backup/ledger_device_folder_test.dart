import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
final _t0 = DateTime.utc(2026, 3, 1);
const _other =
    '0e5751c026e543b2e8ab2eb06099daa1d1e5df47778f7787faab45cdf12fe3a8';
const _hash =
    'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262';
const _oldFolder = 'stube:files:folder:00000000-0000-4000-8000-000000000001';
const _newFolder = 'stube:files:folder:00000000-0000-4000-8000-000000000002';
const _otherFolder = 'stube:files:folder:00000000-0000-4000-8000-000000000003';

AssetKey _key(int n) =>
    AssetKey(deviceId: 'dev-1', localId: 'IMG_$n', resource: 'photo');

Future<BackupLedger> _ledger() async {
  final ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
  addTearDown(ledger.close);
  for (final id in ['dev-1', 'dev-2']) {
    await ledger.registerDevice(
      id: id,
      owner: _scope,
      household: 'h1',
      name: 'Pixel $id',
      createdAt: _t0,
    );
  }
  return ledger;
}

Future<void> _scanned(BackupLedger ledger, AssetKey key) =>
    ledger.recordScan(key.deviceId, [
      ScannedResource(
        localId: key.localId,
        resource: key.resource,
        modifiedAt: _t0,
      ),
    ]);

Future<void> _done(BackupLedger ledger, AssetKey key) async {
  await _scanned(ledger, key);
  await ledger.markHashing(key);
  await ledger.recordHash(key, blake3: _hash, size: 10);
  await ledger.markUploading(key);
  await ledger.markLinking(key);
  await ledger.markDone(key, fileId: 'f-${key.localId}', fileName: 'a.jpg');
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  group('renaming a device', () {
    test('changes only that device', () async {
      final ledger = await _ledger();

      await ledger.renameDevice('dev-1', 'Ada Pixel');

      final names = {for (final d in await ledger.devices()) d.id: d.name};
      expect(names, {'dev-1': 'Ada Pixel', 'dev-2': 'Pixel dev-2'});
    });

    test('refuses an empty name and an unknown device', () async {
      final ledger = await _ledger();

      expect(() => ledger.renameDevice('dev-1', '   '), throwsArgumentError);
      await expectLater(
        ledger.renameDevice('nope', 'x'),
        throwsA(isA<LedgerUnknownDevice>()),
      );
      expect((await ledger.devices()).first.name, 'Pixel dev-1');
    });
  });

  group('binding the first folder', () {
    test('binds once and never swaps a folder that is bound', () async {
      final ledger = await _ledger();

      final first = await ledger.bindRootFolder('dev-1', _oldFolder);
      final second = await ledger.bindRootFolder('dev-1', _newFolder);

      expect((first, second), (true, false));
      final device = (await ledger.devices()).firstWhere(
        (d) => d.id == 'dev-1',
      );
      expect(device.rootFolderId, _oldFolder);
    });

    test('an unknown device is not bound', () async {
      final ledger = await _ledger();

      await expectLater(
        ledger.bindRootFolder('nope', _oldFolder),
        throwsA(isA<LedgerUnknownDevice>()),
      );
    });
  });

  group('replacing the root folder', () {
    test(
      'points the device at the new folder and requeues what was done',
      () async {
        final ledger = await _ledger();
        await ledger.bindRootFolder('dev-1', _oldFolder);
        await _done(ledger, _key(1));
        await _done(ledger, _key(2));
        await _scanned(ledger, _key(3));
        final skipped = _key(4);
        await _scanned(ledger, skipped);
        await ledger.markHashing(skipped);
        await ledger.markSkipped(skipped, problem: 'payload-too-large');

        final requeued = await ledger.replaceRootFolder(
          'dev-1',
          _newFolder,
          expectedOld: _oldFolder,
        );

        expect(requeued, 2);
        final device = (await ledger.devices()).firstWhere(
          (d) => d.id == 'dev-1',
        );
        expect(device.rootFolderId, _newFolder);
        for (final n in [1, 2]) {
          final row = (await ledger.asset(_key(n)))!;
          expect(row.status, 'pending');
          expect([
            row.fileId,
            row.fileName,
            row.fileBlake3,
            row.fileSize,
            row.blake3,
          ], everyElement(isNull));
          expect(row.attempts, 0);
        }
        expect((await ledger.asset(_key(3)))!.status, 'pending');
        final kept = (await ledger.asset(skipped))!;
        expect(
          (kept.status, kept.lastProblem),
          ('skipped', 'payload-too-large'),
        );
      },
    );

    test('leaves another device alone', () async {
      final ledger = await _ledger();
      await ledger.bindRootFolder('dev-1', _oldFolder);
      await ledger.bindRootFolder('dev-2', _oldFolder);
      final other = AssetKey(
        deviceId: 'dev-2',
        localId: 'IMG_1',
        resource: 'photo',
      );
      await _done(ledger, other);

      await ledger.replaceRootFolder(
        'dev-1',
        _newFolder,
        expectedOld: _oldFolder,
      );

      expect((await ledger.asset(other))!.status, 'done');
      final dev2 = (await ledger.devices()).firstWhere((d) => d.id == 'dev-2');
      expect(dev2.rootFolderId, _oldFolder);
    });

    test('a call that expected another old folder changes nothing', () async {
      final ledger = await _ledger();
      await ledger.bindRootFolder('dev-1', _newFolder);
      await _done(ledger, _key(1));

      final result = await ledger.replaceRootFolder(
        'dev-1',
        _otherFolder,
        expectedOld: _oldFolder,
      );

      expect(result, isNull);
      final device = (await ledger.devices()).firstWhere(
        (d) => d.id == 'dev-1',
      );
      expect(device.rootFolderId, _newFolder);
      final row = (await ledger.asset(_key(1)))!;
      expect((row.status, row.fileId), ('done', 'f-IMG_1'));
    });

    test(
      'a_same_bytes_rescan_after_a_recreate_cannot_keep_the_old_link',
      () async {
        final ledger = await _ledger();
        await ledger.bindRootFolder('dev-1', _oldFolder);
        await _done(ledger, _key(1));

        await ledger.replaceRootFolder(
          'dev-1',
          _newFolder,
          expectedOld: _oldFolder,
        );
        await ledger.recordScan('dev-1', [
          ScannedResource(
            localId: 'IMG_1',
            resource: 'photo',
            modifiedAt: DateTime.utc(2026, 3, 2),
          ),
        ]);
        await ledger.markHashing(_key(1));
        await ledger.recordHash(_key(1), blake3: _hash, size: 10);

        await expectLater(
          ledger.keepLinkedFile(_key(1)),
          throwsA(isA<LedgerInvalidTransition>()),
        );
        expect((await ledger.asset(_key(1)))!.status, 'hashing');
      },
    );

    test('rows that are not done lose the old link and keep their state and upload', () async {
      final ledger = await _ledger();
      await ledger.bindRootFolder('dev-1', _oldFolder);
      // Linked once, then edited: pending, with the old link kept as evidence.
      await _done(ledger, _key(1));
      await ledger.recordScan('dev-1', [
        ScannedResource(
          localId: 'IMG_1',
          resource: 'photo',
          modifiedAt: DateTime.utc(2026, 3, 2),
        ),
      ]);
      // Edited again and now uploading, with a resumable upload saved.
      await ledger.markHashing(_key(1));
      await ledger.recordHash(_key(1), blake3: _other, size: 7);
      await ledger.markUploading(_key(1));
      await ledger.saveUploadState(
        _key(1),
        blake3: _other,
        size: 7,
        idemKey: 'k1',
        uploadUrl: 'https://home.example/u/1',
      );
      // Skipped after a first link.
      await _done(ledger, _key(2));
      await ledger.recordScan('dev-1', [
        ScannedResource(
          localId: 'IMG_2',
          resource: 'photo',
          modifiedAt: DateTime.utc(2026, 3, 2),
        ),
      ]);
      await ledger.markHashing(_key(2));
      await ledger.markSkipped(_key(2), problem: 'payload-too-large');

      await ledger.replaceRootFolder(
        'dev-1',
        _newFolder,
        expectedOld: _oldFolder,
      );

      final uploading = (await ledger.asset(_key(1)))!;
      expect(uploading.status, 'uploading');
      expect([
        uploading.fileId,
        uploading.fileName,
        uploading.fileBlake3,
        uploading.fileSize,
      ], everyElement(isNull));
      expect(
        [
          uploading.uploadUrl,
          uploading.idemKey,
          uploading.uploadBlake3,
          uploading.blake3,
        ],
        ['https://home.example/u/1', 'k1', _other, _other],
      );
      final skipped = (await ledger.asset(_key(2)))!;
      expect(
        (skipped.status, skipped.lastProblem),
        ('skipped', 'payload-too-large'),
      );
      expect(skipped.fileId, isNull);
      expect(skipped.fileBlake3, isNull);
    });

    test('an unknown device changes nothing', () async {
      final ledger = await _ledger();

      await expectLater(
        ledger.replaceRootFolder('nope', _newFolder, expectedOld: null),
        throwsA(isA<LedgerUnknownDevice>()),
      );
    });
  });
}
