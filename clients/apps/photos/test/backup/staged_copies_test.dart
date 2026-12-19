// The uploader's durable hold on a staged copy: accepted under a name made from its key,
// found again from the ledger row alone, replaced when the same key arrives twice.

import 'dart:io';
import 'dart:typed_data';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_stage.dart';
import 'package:photos/backup/library_identity.dart';
import 'package:photos/backup/media_store_bridge.dart';
import 'package:photos/backup/media_store_content.dart';
import 'package:photos/backup/media_store_platform.dart';
import 'package:photos/backup/photo_manager_library_source.dart';
import 'package:photos/backup/staged_copies.dart';
import 'package:stube_core/hashing.dart';

import 'support/fake_media_store.dart';
import 'support/fake_photo_library_platform.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _gib = 1 << 30;
const _primary = MediaStoreVolume(name: 'external_primary', version: '1337');

String _hashOf(List<int> bytes) =>
    (Blake3Hasher()..update(bytes)).finalizeHex();

Uint8List _bytes(int seed, int length) =>
    Uint8List.fromList([for (var i = 0; i < length; i++) (seed + i) % 256]);

AssetKey _key(int id) => AssetKey(
  deviceId: 'dev-1',
  localId: AndroidMediaIdentity(
    volume: _primary.name,
    version: _primary.version,
    mediaId: '$id',
  ).canonical,
  resource: 'photo',
);

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupLedger ledger;
  late Directory staging;
  late FakeMediaStore store;
  late PhotoManagerLibrarySource source;
  late StagedCopies copies;

  Future<StagePassOutcome> pass({
    Future<void> Function(StagedBackupItem item)? onStaged,
  }) => stageBackup(
    source: source,
    ledger: ledger,
    deviceId: 'dev-1',
    directory: staging,
    freeBytes: () async => 100 * _gib,
    onStaged: onStaged ?? (item) async => copies.accept(item),
  );

  setUp(() async {
    ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'Pixel',
      createdAt: DateTime.utc(2026, 3, 1),
    );
    staging = Directory.systemTemp.createTempSync('staged_copies');
    copies = StagedCopies(staging);
    store =
        FakeMediaStore(
            [_primary],
            {
              'external_primary': [
                row(1, 'IMG_1.jpg', added: 300),
                row(2, 'IMG_2.jpg', added: 200),
              ],
            },
          )
          ..content['external_primary/1'] = _bytes(1, 30)
          ..content['external_primary/2'] = _bytes(2, 50);
    source = PhotoManagerLibrarySource(
      MediaStorePlatform(
        store,
        permissionSource: FakePhotoLibraryPlatform(const []),
      ),
      content: MediaStoreContent(store, chunkSize: 8),
    );
  });
  tearDown(() async {
    await ledger.close();
    staging.deleteSync(recursive: true);
  });

  List<String> names() =>
      [for (final f in staging.listSync()) f.path.split('/').last]..sort();

  test('an_accepted_copy_is_found_again_from_its_row_alone', () async {
    await pass();

    final k = _key(1);
    final row1 = (await ledger.asset(k))!;
    expect(row1.status, 'uploading');
    final found = (await copies.find(row1))!;
    expect(found.file.readAsBytesSync(), _bytes(1, 30));
    expect(found.blake3, _hashOf(_bytes(1, 30)));
    expect(found.size, 30);
    expect(
      names(),
      everyElement(matches(r'^[0-9a-f]{64}\.staged$')),
      reason: 'no local id, file name or `.part` in a name',
    );
    expect(names(), hasLength(2));
  });

  test('a_repeated_handover_of_one_key_leaves_one_copy', () async {
    await pass();
    final k = _key(1);
    await ledger.releaseHash(k); // the uploader gave the row up...
    await ledger.markHashing(k); // ...and a later pass reads it again
    final before = names();

    final again = await stageBackup(
      source: source,
      ledger: ledger,
      deviceId: 'dev-1',
      directory: staging,
      freeBytes: () async => 100 * _gib,
      onStaged: (item) async => copies.accept(item),
    );

    expect((again as StageFinished).counts.staged, 1);
    expect(
      names(),
      before,
      reason: 'the second copy took the first one\'s name',
    );
    expect(
      (await copies.find((await ledger.asset(k))!))!.file.readAsBytesSync(),
      _bytes(1, 30),
    );
  });

  test('a_missing_or_resized_copy_is_not_found', () async {
    await pass();
    final k = _key(1);
    final r = (await ledger.asset(k))!;

    copies.fileFor(k).writeAsBytesSync([1, 2, 3]);
    expect(await copies.find(r), isNull, reason: 'wrong size');
    await copies.discard(k);
    expect(await copies.find(r), isNull, reason: 'gone');
    await copies.discard(k); // and discarding twice is fine

    await ledger.releaseHash(_key(2));
    expect(await copies.find((await ledger.asset(_key(2)))!), isNull);
  });

  test('live_paths_lists_accepted_copies_and_not_unaccepted_ones', () async {
    await pass(
      onStaged: (item) async {
        if (item.key == _key(1)) await copies.accept(item);
      },
    );

    final live = await copies.livePaths();

    expect(live, {copies.fileFor(_key(1)).path});
    // The second copy was never accepted: it stays a `.part` for the sweep.
    expect(names().where((n) => n.endsWith('.part')), hasLength(1));
    for (final f in staging.listSync().whereType<File>()) {
      if (f.path.endsWith('.part')) f.deleteSync();
    }
  });

  test('a_directory_that_does_not_exist_has_no_live_paths', () async {
    expect(
      await StagedCopies(Directory('${staging.path}/never')).livePaths(),
      isEmpty,
    );
  });

  test('a_failing_rename_leaves_the_copy_with_the_caller', () async {
    late StagedBackupItem held;
    await expectLater(
      pass(
        onStaged: (item) async {
          held = item;
          await StagedCopies(Directory('${staging.path}/other')).accept(item);
        },
      ),
      throwsA(isA<FileSystemException>()),
    );

    expect(
      held.staged.file.existsSync(),
      isFalse,
      reason: 'the pass removed it',
    );
    expect((await ledger.asset(held.key))!.status, 'pending');
  });
}
