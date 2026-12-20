// Continuing a backup of an existing device folder inside the ordinary stage pass (mobile-apps
// 17.2): a resource is read and hashed once, as ever; when the folder holds that content the row
// becomes `done` with its link in one guarded ledger write and the copy is removed, otherwise it
// goes to the ordinary handover. Real ledger, Android's real source stack over a fake MediaStore;
// the folder's files are a map the test holds.

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:drift/drift.dart'
    show ApplyInterceptor, QueryExecutor, QueryInterceptor, driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_stage.dart';
import 'package:photos/backup/continue_reconciliation.dart';
import 'package:photos/backup/continued_folder.dart';
import 'package:photos/backup/library_identity.dart';
import 'package:photos/backup/media_store_bridge.dart';
import 'package:photos/backup/media_store_content.dart';
import 'package:photos/backup/media_store_platform.dart';
import 'package:photos/backup/photo_manager_library_source.dart';
import 'package:stube_core/hashing.dart';

import 'support/fake_media_store.dart';
import 'support/fake_photo_library_platform.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _folder = 'stube:files:folder:00000000-0000-4000-8000-0000000000f1';
const _other = 'stube:files:folder:00000000-0000-4000-8000-0000000000f2';
const primary = MediaStoreVolume(name: 'external_primary', version: '1337');
const card = MediaStoreVolume(name: '0A1B-2C3D', version: '77');

String hashOf(List<int> bytes) => (Blake3Hasher()..update(bytes)).finalizeHex();

Uint8List bytes(int seed, int length) =>
    Uint8List.fromList([for (var i = 0; i < length; i++) (seed + i) % 256]);

String idOf(MediaStoreVolume v, int id) => AndroidMediaIdentity(
  volume: v.name,
  version: v.version,
  mediaId: '$id',
).canonical;

String fileId(int n) =>
    'stube:files:file:0193a4f2-7c1e-7b3a-9f00-${n.toRadixString(16).padLeft(12, '0')}';

MediaStoreRow row0(
  int id,
  String name,
  int added, {
  bool video = false,
  int modified = 1772409600,
}) => row(id, name, added: added, video: video, modified: modified);

/// Fails the write that makes a row `done`, once armed.
final class _FailDone extends QueryInterceptor {
  var armed = false;

  @override
  Future<int> runUpdate(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) {
    if (armed && statement.contains('"asset"') && args.contains('done')) {
      throw StateError('disk full /secret/path');
    }
    return super.runUpdate(executor, statement, args);
  }
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupLedger ledger;
  late _FailDone failing;
  late Directory staging;
  late FakeMediaStore store;
  late PhotoManagerLibrarySource source;
  late List<StagedBackupItem> handed;
  Future<void>? cancel;

  // What the chosen folder holds: hash → the Files file.
  late Map<String, KnownFile> folderFiles;
  // Told of every lookup, before it answers.
  Future<void> Function(String hash)? onLookup;
  late List<String> looked;

  AssetKey key(MediaStoreVolume v, int id, [String resource = 'photo']) =>
      AssetKey(deviceId: 'dev-1', localId: idOf(v, id), resource: resource);

  ContinuedFolder continued({String folder = _folder}) => ContinuedFolder(
    folderId: folder,
    knownFile: (hash) async {
      looked.add(hash);
      await onLookup?.call(hash);
      return folderFiles[hash];
    },
  );

  Future<StagePassOutcome> pass({
    ContinuedFolder? continuing,
    Future<void> Function(StagedBackupItem item)? onStaged,
    Future<void> Function(AssetKey key)? onUploading,
  }) => stageBackup(
    source: source,
    ledger: ledger,
    deviceId: 'dev-1',
    directory: staging,
    freeBytes: () async => 1 << 40,
    cancel: cancel,
    continued: continuing,
    onStaged:
        onStaged ??
        (item) async {
          handed.add(item);
        },
    onUploading: onUploading,
  );

  Future<AssetRow> row(AssetKey k) async => (await ledger.asset(k))!;

  List<String> leftovers() => [
    for (final f in staging.listSync()) f.path.split('/').last,
  ];

  setUp(() async {
    failing = _FailDone();
    ledger = await BackupLedger.open(
      NativeDatabase.memory().interceptWith(failing),
      _scope,
    );
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'Pixel',
      createdAt: DateTime.utc(2026, 3, 1),
    );
    expect(await ledger.bindRootFolder('dev-1', _folder), isTrue);
    staging = Directory.systemTemp.createTempSync('stage_continue');
    store =
        FakeMediaStore(
            [primary, card],
            {
              'external_primary': [
                row0(1, 'IMG_1.jpg', 300),
                row0(2, 'VID_2.mp4', 200, video: true),
              ],
              '0A1B-2C3D': [row0(1, 'IMG_3.jpg', 100)],
            },
          )
          ..content['external_primary/1'] = bytes(1, 30)
          ..content['external_primary/2'] = bytes(2, 50)
          ..content['0A1B-2C3D/1'] = bytes(3, 20);
    source = PhotoManagerLibrarySource(
      MediaStorePlatform(
        store,
        permissionSource: FakePhotoLibraryPlatform(const []),
      ),
      pageSize: 2,
      content: MediaStoreContent(store, chunkSize: 8),
    );
    handed = [];
    folderFiles = {};
    looked = [];
    onLookup = null;
    cancel = null;
  });

  tearDown(() async {
    for (final item in handed) {
      await item.staged.discard();
    }
    await ledger.close();
    staging.deleteSync(recursive: true);
  });

  group('a resource the folder holds', () {
    test(
      'continue_adopts_a_hashed_resource_without_upload_and_removes_its_copy',
      () async {
        folderFiles[hashOf(bytes(1, 30))] = KnownFile(fileId: fileId(1));

        final outcome = await pass(continuing: continued());

        final counts = (outcome as StageFinished).counts;
        expect((counts.adopted, counts.staged), (1, 2));
        final adopted = await row(key(primary, 1));
        expect(adopted.status, 'done');
        expect(
          (adopted.fileId, adopted.fileName),
          (fileId(1), 'IMG_1.jpg'),
          reason: 'the resource\'s own name when the source gave none',
        );
        expect((adopted.blake3, adopted.size), (hashOf(bytes(1, 30)), 30));
        expect(
          (adopted.fileBlake3, adopted.fileSize),
          (hashOf(bytes(1, 30)), 30),
        );
        expect(
          (adopted.attempts, adopted.uploadUrl, adopted.idemKey),
          (0, null, null),
        );
        expect(handed.map((i) => i.uploadName), ['VID_2.mp4', 'IMG_3.jpg']);
        expect(
          leftovers(),
          hasLength(2),
          reason: 'only the copies that were handed over remain',
        );
        expect(
          (await ledger.uploadQueue('dev-1')).map((r) => r.localId),
          isNot(contains(idOf(primary, 1))),
        );
      },
    );

    test('the real name of the folder\'s file is the one recorded', () async {
      folderFiles[hashOf(bytes(1, 30))] = KnownFile(
        fileId: fileId(1),
        name: 'IMG_0001 (from the folder).jpg',
      );

      await pass(continuing: continued());

      expect(
        (await row(key(primary, 1))).fileName,
        'IMG_0001 (from the folder).jpg',
      );
    });

    test('a later pass does not open an adopted resource again', () async {
      folderFiles[hashOf(bytes(1, 30))] = KnownFile(fileId: fileId(1));
      await pass(continuing: continued());
      final opens = store.opens.length;

      await pass(continuing: continued());

      expect(
        store.opens.length,
        opens,
        reason: 'adopted and handed over: no reads',
      );
      expect((await row(key(primary, 1))).status, 'done');
    });
  });

  group('a resource the folder does not hold', () {
    test('is read once and handed over as ever', () async {
      folderFiles[hashOf(bytes(1, 30))] = KnownFile(fileId: fileId(1));

      final outcome = await pass(continuing: continued());

      expect((outcome as StageFinished).counts.staged, 2);
      expect(
        store.opens,
        hasLength(3),
        reason: 'one read per resource, matched or not',
      );
      expect(looked, hasLength(3), reason: 'asked once per hash');
      final miss = await row(key(primary, 2, 'video'));
      expect(
        (miss.status, miss.blake3, miss.fileId),
        ('uploading', hashOf(bytes(2, 50)), null),
      );
    });

    test('with nothing continued the pass is the ordinary one', () async {
      folderFiles[hashOf(bytes(1, 30))] = KnownFile(fileId: fileId(1));

      final outcome = await pass();

      final counts = (outcome as StageFinished).counts;
      expect((counts.adopted, counts.staged), (0, 3));
      expect(looked, isEmpty);
      expect((await row(key(primary, 1))).status, 'uploading');
    });
  });

  test(
    'a resource with a link of its own keeps it and is never adopted',
    () async {
      await pass();
      final k = key(primary, 1);
      await ledger.markLinking(k);
      await ledger.markDone(k, fileId: fileId(9), fileName: 'IMG_1.jpg');
      for (final item in handed) {
        await item.staged.discard();
      }
      handed.clear();
      store.rows['external_primary']![0] = row0(
        1,
        'IMG_1.jpg',
        300,
        modified: 1772500000,
      );
      store.content['external_primary/1'] = bytes(9, 31);
      // The edit's content happens to be in the folder, under another file.
      folderFiles[hashOf(bytes(9, 31))] = KnownFile(fileId: fileId(5));
      looked.clear();

      final outcome = await pass(continuing: continued());

      expect((outcome as StageFinished).counts.adopted, 0);
      final edited = handed.single;
      expect(edited.key, k);
      expect(
        edited.uploadName,
        matches(r'^IMG_1 \(edited \d{4}-\d{2}-\d{2}\)\.jpg$'),
      );
      expect((await row(k)).fileId, fileId(9), reason: 'the link stays');
    },
  );

  group('a row that changed meanwhile', () {
    test('a resource scanned again is not written and not uploaded', () async {
      folderFiles[hashOf(bytes(1, 30))] = KnownFile(fileId: fileId(1));
      onLookup = (hash) async {
        if (hash != hashOf(bytes(1, 30))) return;
        // The library moves the item's modified time while the pass holds its copy.
        await ledger.recordScan('dev-1', [
          ScannedResource(
            localId: idOf(primary, 1),
            resource: 'photo',
            modifiedAt: DateTime.utc(2027, 1, 1),
          ),
        ]);
      };

      final outcome = await pass(continuing: continued());

      final counts = (outcome as StageFinished).counts;
      expect((counts.adopted, counts.skippedStale, counts.staged), (0, 1, 2));
      final r = await row(key(primary, 1));
      expect((r.status, r.fileId, r.blake3), ('pending', null, null));
      expect(handed.map((i) => i.key), isNot(contains(key(primary, 1))));
      expect(leftovers(), hasLength(2), reason: 'its copy was removed');
    });

    test(
      'a folder that was rebound stops the pass: nothing is written or sent',
      () async {
        folderFiles[hashOf(bytes(1, 30))] = KnownFile(fileId: fileId(1));
        onLookup = (hash) async {
          await ledger.replaceRootFolder('dev-1', _other, expectedOld: _folder);
        };

        await expectLater(
          pass(continuing: continued()),
          throwsA(
            isA<ContinueRefused>().having(
              (e) => e.reason,
              'reason',
              ContinueRefusal.folderNotBound,
            ),
          ),
        );

        final r = await row(key(primary, 1));
        expect(
          (r.status, r.fileId, r.blake3),
          ('pending', null, null),
          reason: 'released, so a later run hashes it again',
        );
        expect(handed, isEmpty, reason: 'no fallback upload');
        expect(leftovers(), isEmpty);
      },
    );

    test(
      'a continued folder that is not the device\'s is refused before any read',
      () async {
        await expectLater(
          pass(continuing: continued(folder: _other)),
          throwsA(isA<ContinueRefused>()),
        );

        expect(store.opens, isEmpty);
        expect(handed, isEmpty);
      },
    );
  });

  test(
    'a folder source that fails ends the pass with its error and no copy',
    () async {
      onLookup = (_) async => throw StateError('folder unreadable');

      await expectLater(
        pass(continuing: continued()),
        throwsA(isA<StateError>()),
      );

      final r = await row(key(primary, 1));
      expect(
        (r.status, r.blake3, r.fileId),
        ('pending', null, null),
        reason: 'released, so a later pass hashes it again',
      );
      expect(handed, isEmpty, reason: 'no upload without the folder\'s answer');
      expect(leftovers(), isEmpty);
    },
  );

  group('a miss that was held', () {
    final k = key(primary, 1);
    Future<void> rescan() => ledger.recordScan('dev-1', [
      ScannedResource(
        localId: idOf(primary, 1),
        resource: 'photo',
        modifiedAt: DateTime.utc(2027, 1, 1),
      ),
    ]);

    test(
      'a cancel meanwhile stops the pass with nothing handed over',
      () async {
        final gate = Completer<void>();
        cancel = gate.future;
        onLookup = (_) async {
          if (!gate.isCompleted) gate.complete();
        };

        final outcome = await pass(continuing: continued());

        expect((outcome as StageStopped).reason, StageStopReason.cancelled);
        expect(handed, isEmpty, reason: 'no handover after the cancel');
        expect(leftovers(), isEmpty);
        final r = await row(k);
        expect((r.status, r.blake3), ('pending', null), reason: 'released');
      },
    );

    test(
      'a folder rebound meanwhile ends the pass with nothing handed over',
      () async {
        onLookup = (_) async {
          await ledger.replaceRootFolder('dev-1', _other, expectedOld: _folder);
        };

        await expectLater(
          pass(continuing: continued()),
          throwsA(isA<ContinueRefused>()),
        );

        expect(
          handed,
          isEmpty,
          reason: 'no upload for the folder that is gone',
        );
        expect(leftovers(), isEmpty);
        final r = await row(k);
        expect((r.status, r.blake3), ('pending', null));
      },
    );

    test(
      'a row scanned again meanwhile is left to its writer and not handed over',
      () async {
        onLookup = (hash) async {
          if (hash == hashOf(bytes(1, 30))) await rescan();
        };

        final outcome = await pass(continuing: continued());

        final counts = (outcome as StageFinished).counts;
        expect((counts.skippedStale, counts.staged), (1, 2));
        expect(handed.map((i) => i.key), isNot(contains(k)));
        final r = await row(k);
        expect(
          (r.status, r.blake3, r.modifiedAt),
          ('pending', null, DateTime.utc(2027, 1, 1).millisecondsSinceEpoch),
        );
        expect(leftovers(), hasLength(2));
      },
    );

    test(
      'a row another writer hashed anew is not handed over and keeps its hash',
      () async {
        onLookup = (hash) async {
          if (hash != hashOf(bytes(1, 30))) return;
          await rescan();
          await ledger.markHashing(k);
          await ledger.recordHash(k, blake3: 'e' * 64, size: 9);
        };

        final outcome = await pass(continuing: continued());

        expect((outcome as StageFinished).counts.skippedStale, 1);
        expect(handed.map((i) => i.key), isNot(contains(k)));
        final r = await row(k);
        expect((r.status, r.blake3, r.size), ('hashing', 'e' * 64, 9));
      },
    );

    test(
      'a cancel on the last resource still ends the pass as cancelled',
      () async {
        store.rows['external_primary'] = [row0(1, 'IMG_1.jpg', 300)];
        store.rows['0A1B-2C3D'] = [];
        final gate = Completer<void>();
        cancel = gate.future;
        onLookup = (_) async {
          if (!gate.isCompleted) gate.complete();
        };

        final outcome = await pass(continuing: continued());

        expect(outcome, isA<StageStopped>());
        expect(handed, isEmpty);
      },
    );

    test('a row another writer moved on is not handed over', () async {
      onLookup = (hash) async {
        if (hash == hashOf(bytes(1, 30))) await ledger.markUploading(k);
      };

      final outcome = await pass(continuing: continued());

      expect((outcome as StageFinished).counts.skippedStale, 1);
      expect(handed.map((i) => i.key), isNot(contains(k)));
      expect((await row(k)).status, 'uploading', reason: 'theirs, untouched');
    });
  });

  group('a lookup that fails after the row was taken over', () {
    final k = key(primary, 1);

    test('keeps the newer writer\'s hashing row', () async {
      onLookup = (_) async {
        await ledger.recordScan('dev-1', [
          ScannedResource(
            localId: idOf(primary, 1),
            resource: 'photo',
            modifiedAt: DateTime.utc(2027, 1, 1),
          ),
        ]);
        await ledger.markHashing(k);
        await ledger.recordHash(k, blake3: 'f' * 64, size: 5);
        throw StateError('folder unreadable');
      };

      await expectLater(
        pass(continuing: continued()),
        throwsA(isA<StateError>()),
      );

      final r = await row(k);
      expect((r.status, r.blake3, r.size), ('hashing', 'f' * 64, 5));
      expect(handed, isEmpty);
      expect(leftovers(), isEmpty);
    });

    test('keeps a row another writer moved to uploading', () async {
      onLookup = (_) async {
        await ledger.markUploading(k);
        throw StateError('folder unreadable');
      };

      await expectLater(
        pass(continuing: continued()),
        throwsA(isA<StateError>()),
      );

      expect((await row(k)).status, 'uploading');
      expect(leftovers(), isEmpty);
    });

    test(
      'a folder that was rebound keeps a row another writer moved on',
      () async {
        folderFiles[hashOf(bytes(1, 30))] = KnownFile(fileId: fileId(1));
        onLookup = (_) async {
          await ledger.markUploading(k);
          await ledger.replaceRootFolder('dev-1', _other, expectedOld: _folder);
        };

        await expectLater(
          pass(continuing: continued()),
          throwsA(isA<ContinueRefused>()),
        );

        expect((await row(k)).status, 'uploading');
      },
    );
  });

  for (final continuing in [true, false]) {
    test(
      'a handover that was held does not move a row scanned again to uploading '
      '(${continuing ? 'continued' : 'ordinary'})',
      () async {
        final k = key(primary, 1);
        final reached = Completer<void>();
        final release = Completer<void>();
        final told = <AssetKey>[];

        final running = pass(
          continuing: continuing ? continued() : null,
          onStaged: (item) async {
            handed.add(item);
            if (item.key == k) {
              reached.complete();
              await release.future;
            }
          },
          onUploading: (key) async => told.add(key),
        );
        await reached.future;
        await ledger.recordScan('dev-1', [
          ScannedResource(
            localId: idOf(primary, 1),
            resource: 'photo',
            modifiedAt: DateTime.utc(2027, 1, 1),
          ),
        ]);
        release.complete();
        final outcome = await running;

        expect((outcome as StageFinished).counts.skippedStale, 1);
        final r = await row(k);
        expect(
          (r.status, r.blake3, r.modifiedAt),
          ('pending', null, DateTime.utc(2027, 1, 1).millisecondsSinceEpoch),
          reason: 'the new version is not marked uploading',
        );
        expect(
          told,
          isNot(contains(k)),
          reason: 'not announced to the uploader',
        );
      },
    );
  }

  group('a folder rebound while the handover is held', () {
    final k = key(primary, 1);
    Future<void> rebind() =>
        ledger.replaceRootFolder('dev-1', _other, expectedOld: _folder);

    // Holds the handover of IMG_1 until the test lets it go; the others pass at once.
    Future<StagePassOutcome> held({
      required ContinuedFolder? continuing,
      required Future<void> Function() meanwhile,
      required List<AssetKey> told,
    }) async {
      final reached = Completer<void>();
      final release = Completer<void>();
      final running = pass(
        continuing: continuing,
        onStaged: (item) async {
          handed.add(item);
          if (item.key == k) {
            reached.complete();
            await release.future;
          }
        },
        onUploading: (key) async => told.add(key),
      );
      // The pass may end with an error before the hold is released; see it only afterwards.
      final settled = running.then<Object>((o) => o, onError: (Object e) => e);
      await reached.future;
      await meanwhile();
      release.complete();
      final result = await settled;
      if (result is StagePassOutcome) return result;
      throw result;
    }

    test(
      'refuses at the mark: nothing is announced and the row is released',
      () async {
        final told = <AssetKey>[];

        await expectLater(
          held(continuing: continued(), meanwhile: rebind, told: told),
          throwsA(
            isA<ContinueRefused>().having(
              (e) => e.reason,
              'reason',
              ContinueRefusal.folderNotBound,
            ),
          ),
        );

        expect(told, isEmpty, reason: 'zero announcements to the uploader');
        final r = await row(k);
        expect(
          (r.status, r.blake3, r.fileId),
          ('pending', null, null),
          reason: 'not uploading, not linked, and free for a retry',
        );
        expect(handed.map((i) => i.key), [
          k,
        ], reason: 'nothing after the refusal');
        expect(
          handed.single.staged.file.existsSync(),
          isTrue,
          reason: 'the receiver\'s copy is its own to keep or sweep',
        );
      },
    );

    test('the refusal does not depend on a later resource', () async {
      store.rows['external_primary'] = [row0(1, 'IMG_1.jpg', 300)];
      store.rows['0A1B-2C3D'] = [];
      final told = <AssetKey>[];

      await expectLater(
        held(continuing: continued(), meanwhile: rebind, told: told),
        throwsA(isA<ContinueRefused>()),
      );

      expect(told, isEmpty);
      expect((await row(k)).status, 'pending');
    });

    test('a retry for the folder that is bound now goes through', () async {
      await expectLater(
        held(continuing: continued(), meanwhile: rebind, told: <AssetKey>[]),
        throwsA(isA<ContinueRefused>()),
      );
      looked.clear();
      final told = <AssetKey>[];

      final outcome = await pass(
        continuing: continued(folder: _other),
        onUploading: (key) async => told.add(key),
      );

      expect((outcome as StageFinished).counts.staged, 3);
      expect((await row(k)).status, 'uploading');
      expect(told, contains(k));
    });

    test('a replacement writer\'s row is kept', () async {
      final told = <AssetKey>[];

      await expectLater(
        held(
          continuing: continued(),
          meanwhile: () async {
            await rebind();
            await ledger.recordScan('dev-1', [
              ScannedResource(
                localId: idOf(primary, 1),
                resource: 'photo',
                modifiedAt: DateTime.utc(2027, 1, 1),
              ),
            ]);
            await ledger.markHashing(k);
            await ledger.recordHash(k, blake3: 'e' * 64, size: 9);
          },
          told: told,
        ),
        throwsA(isA<ContinueRefused>()),
      );

      expect(told, isEmpty);
      final r = await row(k);
      expect((r.status, r.blake3, r.size), ('hashing', 'e' * 64, 9));
    });

    test(
      'an ordinary pass is not tied to a folder and marks as ever',
      () async {
        final told = <AssetKey>[];

        final outcome = await held(
          continuing: null,
          meanwhile: rebind,
          told: told,
        );

        expect((outcome as StageFinished).counts.staged, 3);
        expect((await row(k)).status, 'uploading');
        expect(told, contains(k));
      },
    );
  });

  group('cancelling', () {
    test(
      'a cancel during the lookup still ends the pass at the next resource',
      () async {
        final gate = Completer<void>();
        cancel = gate.future;
        folderFiles[hashOf(bytes(1, 30))] = KnownFile(fileId: fileId(1));
        onLookup = (_) async {
          if (!gate.isCompleted) gate.complete();
        };

        final outcome = await pass(continuing: continued());

        expect((outcome as StageStopped).reason, StageStopReason.cancelled);
        expect(
          (await row(key(primary, 1))).status,
          'done',
          reason: 'a match that was made is a true write',
        );
        expect(handed, isEmpty, reason: 'nothing else was staged or sent');
        expect(leftovers(), isEmpty);
      },
    );

    test(
      'a cancel during the copy adopts nothing and leaves no copy',
      () async {
        folderFiles[hashOf(bytes(1, 30))] = KnownFile(fileId: fileId(1));
        cancel = Future<void>.value();

        final outcome = await pass(continuing: continued());

        expect((outcome as StageStopped).reason, StageStopReason.cancelled);
        expect(looked, isEmpty);
        expect(handed, isEmpty);
        expect(leftovers(), isEmpty);
      },
    );
  });

  test(
    'a ledger write that fails is thrown, leaves no copy and is retried',
    () async {
      folderFiles[hashOf(bytes(1, 30))] = KnownFile(fileId: fileId(1));
      failing.armed = true;

      await expectLater(
        pass(continuing: continued()),
        throwsA(isA<LedgerWriteFailed>()),
      );

      failing.armed = false;
      final stuck = await row(key(primary, 1));
      expect((stuck.status, stuck.blake3), ('hashing', hashOf(bytes(1, 30))));
      expect(handed, isEmpty);
      expect(leftovers(), isEmpty);

      final outcome = await pass(continuing: continued());

      final counts = (outcome as StageFinished).counts;
      expect((counts.adopted, counts.staged), (1, 2));
      expect((await row(key(primary, 1))).status, 'done');
    },
  );

  group('the ledger move for a hashed row', () {
    final k = AssetKey(deviceId: 'dev-1', localId: 'p1', resource: 'photo');
    final modified = DateTime.utc(2026, 3, 2);

    Future<AssetGeneration> hashing({String blake3 = 'a', int size = 7}) async {
      await ledger.recordScan('dev-1', [
        ScannedResource(localId: 'p1', resource: 'photo', modifiedAt: modified),
      ]);
      await ledger.markHashing(k);
      final hash = blake3.padLeft(64, '0');
      await ledger.recordHash(k, blake3: hash, size: size);
      return (await row(k)).generation!;
    }

    Future<AdoptOutcome> adopt(
      AssetGeneration generation, {
      String folder = _folder,
      String id = 'stube:files:file:0193a4f2-7c1e-7b3a-9f00-000000000001',
    }) => ledger.adoptHashedFile(
      k,
      folderId: folder,
      ifGeneration: generation,
      fileId: id,
      fileName: 'a.jpg',
    );

    test(
      'a hashing row of that generation becomes done in one write',
      () async {
        final generation = await hashing();

        expect(await adopt(generation), AdoptOutcome.adopted);

        final r = await row(k);
        expect((r.status, r.fileName, r.attempts), ('done', 'a.jpg', 0));
        expect((r.fileBlake3, r.fileSize), (r.blake3, r.size));
      },
    );

    test('another folder than the bound one writes nothing', () async {
      final generation = await hashing();

      expect(
        await adopt(generation, folder: _other),
        AdoptOutcome.folderNotBound,
      );
      expect((await row(k)).status, 'hashing');
    });

    test('another generation of the row is kept', () async {
      final generation = await hashing();
      await ledger.releaseHash(k);
      await ledger.markHashing(k);
      await ledger.recordHash(k, blake3: 'b'.padLeft(64, '0'), size: 9);

      expect(await adopt(generation), AdoptOutcome.kept);
      expect((await row(k)).status, 'hashing');
    });

    test('a row that is not hashing is kept', () async {
      final generation = await hashing();
      await ledger.markUploading(k);

      expect(await adopt(generation), AdoptOutcome.kept);
      expect((await row(k)).status, 'uploading');
    });

    test('a row with a link of its own is kept', () async {
      var generation = await hashing();
      await ledger.markLinking(k);
      await ledger.markDone(k, fileId: fileId(9), fileName: 'old.jpg');
      await ledger.recordScan('dev-1', [
        ScannedResource(
          localId: 'p1',
          resource: 'photo',
          modifiedAt: DateTime.utc(2026, 4, 1),
        ),
      ]);
      await ledger.markHashing(k);
      await ledger.recordHash(k, blake3: 'c'.padLeft(64, '0'), size: 11);
      generation = (await row(k)).generation!;

      expect(await adopt(generation), AdoptOutcome.kept);
      expect((await row(k)).fileId, fileId(9));
    });

    test('an absent row is kept and an unknown device is refused', () async {
      expect(
        await adopt(AssetGeneration(modifiedAt: 1, blake3: 'a' * 64, size: 1)),
        AdoptOutcome.kept,
      );
      await expectLater(
        ledger.adoptHashedFile(
          AssetKey(deviceId: 'nope', localId: 'p1', resource: 'photo'),
          folderId: _folder,
          ifGeneration: AssetGeneration(
            modifiedAt: 1,
            blake3: 'a' * 64,
            size: 1,
          ),
          fileId: fileId(1),
          fileName: 'a.jpg',
        ),
        throwsA(isA<LedgerUnknownDevice>()),
      );
    });
  });

  group('a file id the source hands over', () {
    test('is checked as a Files file id when it is made', () {
      for (final bad in [
        '',
        'stube:files:folder:0193a4f2-7c1e-7b3a-9f00-000000000001',
        'stube:files:file:${'-' * 36}',
        'stube:files:file:0193a4f2-7c1e-7b3a-9f00-00000000000G',
      ]) {
        expect(() => KnownFile(fileId: bad), throwsArgumentError, reason: bad);
      }
      expect(KnownFile(fileId: fileId(1)).fileId, fileId(1));
    });
  });
}
