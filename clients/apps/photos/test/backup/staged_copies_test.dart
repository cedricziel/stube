// The uploader's durable hold on a staged copy: accepted under a name made from its key and
// content, found again with its upload name from the ledger row alone, never reading or
// removing anything outside the staging directory.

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
import 'package:photos/backup/resource_staging.dart';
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

AssetKey _key(int id, {String device = 'dev-1'}) => AssetKey(
  deviceId: device,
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
  late Directory root;
  late Directory staging;
  late Directory outside;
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

  Future<AssetRow> rowOf(AssetKey k) async => (await ledger.asset(k))!;

  setUp(() async {
    ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'Pixel',
      createdAt: DateTime.utc(2026, 3, 1),
    );
    root = Directory.systemTemp.createTempSync('staged_copies');
    staging = Directory('${root.path}/staging')..createSync();
    outside = Directory('${root.path}/outside')..createSync();
    copies = StagedCopies(staging, deviceId: 'dev-1');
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
    root.deleteSync(recursive: true);
  });

  List<String> names() =>
      [for (final f in staging.listSync()) f.path.split('/').last]..sort();

  File copyOf(AssetRow r) => copies.fileFor(_key(1), r.blake3!);

  test('an_accepted_copy_is_found_again_with_its_name_from_its_row_alone', () async {
    await pass();

    final row1 = await rowOf(_key(1));
    expect(row1.status, 'uploading');
    // A restart builds everything again; only the row and the directory remain.
    final found = (await StagedCopies(staging, deviceId: 'dev-1').find(row1))!;
    expect(found.resource.file.readAsBytesSync(), _bytes(1, 30));
    expect(found.resource.blake3, _hashOf(_bytes(1, 30)));
    expect(found.resource.size, 30);
    expect(found.uploadName, 'IMG_1.jpg');
    expect(
      names().where((n) => !n.endsWith('.name')),
      everyElement(matches(r'^[0-9a-f]{32}-[0-9a-f]{64}\.staged$')),
      reason: 'no local id, file name or `.part` in a name',
    );
    expect(names(), hasLength(4), reason: 'two copies and their names');
  });

  test('a_repeated_handover_of_one_key_leaves_one_copy', () async {
    await pass();
    final k = _key(1);
    await ledger.releaseHash(k);
    await ledger.markHashing(k);
    final before = names();

    final again = await pass();

    expect((again as StageFinished).counts.staged, 1);
    expect(names(), before);
    expect((await copies.find(await rowOf(k)))!.uploadName, 'IMG_1.jpg');
  });

  test('an_edit_replaces_the_old_content_and_a_stale_discard_cannot_take_the_new_copy', () async {
    await pass();
    final k = _key(1);
    final old = await rowOf(k);
    final oldHash = old.blake3!;
    await ledger.releaseHash(k);
    await ledger.markHashing(k);
    store.content['external_primary/1'] = _bytes(9, 33);

    await pass();

    final fresh = await rowOf(k);
    expect(fresh.blake3, isNot(oldHash));
    expect(
      copies.fileFor(k, oldHash).existsSync(),
      isFalse,
      reason: 'old content removed',
    );
    expect(
      await copies.find(old),
      isNull,
      reason: 'the old row no longer finds anything',
    );
    // A run that outlived the edit cleans up after itself, not after the new content.
    await copies.discard(k, oldHash);
    expect((await copies.find(fresh))!.resource.file.existsSync(), isTrue);
  });

  test('a_missing_resized_or_unnamed_copy_is_not_found', () async {
    await pass();
    final k = _key(1);
    final r = await rowOf(k);
    final file = copyOf(r);

    final good = file.readAsBytesSync();
    file.writeAsBytesSync([1, 2, 3]);
    expect(await copies.find(r), isNull, reason: 'wrong size');
    file.writeAsBytesSync(good);
    File('${file.path}.name').deleteSync();
    expect(await copies.find(r), isNull, reason: 'no name to link under');
    await copies.discard(k, r.blake3!);
    expect(await copies.find(r), isNull, reason: 'gone');
    await copies.discard(k, r.blake3!); // and discarding twice is fine

    await ledger.releaseHash(_key(2));
    expect(await copies.find(await rowOf(_key(2))), isNull);
  });

  for (final bad in [
    '{"name": ""}',
    '{"name": "../escape.jpg"}',
    '{"name": 12}',
    'not json',
    '[]',
  ]) {
    test('an_unusable_name_file_is_a_missing_copy_${bad.hashCode}', () async {
      await pass();
      final r = await rowOf(_key(1));
      File('${copyOf(r).path}.name').writeAsStringSync(bad);

      expect(await copies.find(r), isNull);
    });
  }

  test(
    'a_key_of_another_device_is_refused_before_the_disk_is_touched',
    () async {
      await pass();
      final foreign = _key(1, device: 'dev-2');
      final before = names();

      expect(() => copies.fileFor(foreign, 'ab' * 32), throwsArgumentError);
      await expectLater(
        copies.discard(foreign, 'ab' * 32),
        throwsArgumentError,
      );
      await expectLater(
        copies.accept(
          StagedBackupItem(
            key: foreign,
            uploadName: 'x.jpg',
            staged: (await copies.find(await rowOf(_key(1))))!.resource,
          ),
        ),
        throwsArgumentError,
      );
      expect(names(), before);
    },
  );

  test('live_paths_lists_accepted_copies_and_not_unaccepted_ones', () async {
    await pass(
      onStaged: (item) async {
        if (item.key == _key(1)) await copies.accept(item);
      },
    );

    final live = await copies.livePaths();

    expect(live, {copyOf(await rowOf(_key(1))).path});
    expect(names().where((n) => n.endsWith('.part')), hasLength(1));
  });

  test('a_directory_that_does_not_exist_has_no_live_paths', () async {
    expect(
      await StagedCopies(
        Directory('${root.path}/never'),
        deviceId: 'dev-1',
      ).livePaths(),
      isEmpty,
    );
  });

  test('a_failing_rename_leaves_the_copy_with_the_caller', () async {
    late StagedBackupItem held;
    await expectLater(
      pass(
        onStaged: (item) async {
          held = item;
          await StagedCopies(
            Directory('${root.path}/other'),
            deviceId: 'dev-1',
          ).accept(item);
        },
      ),
      throwsA(isA<StagedCopiesUnsafe>()),
    );

    expect(
      held.staged.file.existsSync(),
      isFalse,
      reason: 'the pass removed it',
    );
    expect((await ledger.asset(held.key))!.status, 'pending');
  });

  group('the handover is committed once the copy is renamed', () {
    final stale = 'a' * 64;

    String prefixOfKey1() => copies
        .fileFor(_key(1), stale)
        .path
        .replaceFirst(RegExp('$stale\\.staged\$'), '');

    test(
      'a_stale_directory_under_an_old_content_name_does_not_fail_the_handover',
      () async {
        final staleDirs = [
          Directory('${prefixOfKey1()}$stale.staged')..createSync(),
          Directory('${prefixOfKey1()}$stale.staged.name')..createSync(),
        ];
        File('${staleDirs.first.path}/inner').writeAsStringSync('x');

        await pass();

        final r = await rowOf(_key(1));
        expect(r.status, 'uploading', reason: 'the handover succeeded');
        // After a restart the copy and its name are found again.
        final found = await StagedCopies(staging, deviceId: 'dev-1').find(r);
        expect(found!.uploadName, 'IMG_1.jpg');
        expect(found.resource.file.readAsBytesSync(), _bytes(1, 30));
        expect(staleDirs.every((d) => d.existsSync()), isTrue);
        expect(File('${staleDirs.first.path}/inner').existsSync(), isTrue);
      },
    );

    test('only_files_named_exactly_as_old_copies_are_removed', () async {
      final oldCopy = File('${prefixOfKey1()}$stale.staged')
        ..writeAsStringSync('old');
      final oldName = File('${oldCopy.path}.name')..writeAsStringSync('{}');
      final lookalikes = [
        File('${prefixOfKey1()}$stale.staged.tmp'),
        File('${prefixOfKey1()}notahash.staged'),
        File('${prefixOfKey1()}$stale.part'),
      ];
      for (final f in lookalikes) {
        f.writeAsStringSync('keep');
      }

      await pass();

      expect(oldCopy.existsSync(), isFalse);
      expect(oldName.existsSync(), isFalse);
      expect(lookalikes.every((f) => f.existsSync()), isTrue);
    });

    test('a_listing_failure_after_the_rename_still_reports_the_copy', () async {
      late StagedBackupItem held;
      await pass(onStaged: (item) async => held = item);
      // Writable but not listable: the rename works, the cleanup's listing cannot.
      await Process.run('chmod', ['300', staging.path]);
      try {
        final accepted = await copies.accept(held);

        expect(accepted.uploadName, held.uploadName);
        expect(File(accepted.resource.file.path).existsSync(), isTrue);
      } finally {
        await Process.run('chmod', ['700', staging.path]);
      }
      final r = await rowOf(held.key);
      expect((await copies.find(r))!.uploadName, held.uploadName);
    });

    test('a_linked_source_is_refused_before_the_name_is_written', () async {
      await pass(onStaged: (item) async {});
      final r = await rowOf(_key(1));
      final secret = File('${outside.path}/secret.jpg')
        ..writeAsBytesSync(_bytes(1, 30));
      final link = Link('${staging.path}/source.part')..createSync(secret.path);
      final item = StagedBackupItem(
        key: _key(1),
        uploadName: 'poison.jpg',
        staged: StagedResource.existing(
          File(link.path),
          blake3: r.blake3!,
          size: 30,
        ),
      );
      final before = names();

      await expectLater(
        copies.accept(item),
        throwsA(isA<StagedCopiesUnsafe>()),
      );

      expect(names(), before, reason: 'no copy and no name were written');
      expect(link.existsSync(), isTrue, reason: 'still the caller\'s');
      expect(secret.readAsBytesSync(), _bytes(1, 30));
    });

    test(
      'a_directory_as_source_is_refused_before_the_name_is_written',
      () async {
        await pass(onStaged: (item) async {});
        final r = await rowOf(_key(1));
        final dir = Directory('${staging.path}/source.part')..createSync();
        final item = StagedBackupItem(
          key: _key(1),
          uploadName: 'poison.jpg',
          staged: StagedResource.existing(
            File(dir.path),
            blake3: r.blake3!,
            size: 30,
          ),
        );
        final before = names();

        await expectLater(
          copies.accept(item),
          throwsA(isA<StagedCopiesUnsafe>()),
        );

        expect(names(), before);
      },
    );
  });

  group('links', () {
    late File secret;
    setUp(() {
      secret = File('${outside.path}/secret.jpg')
        ..writeAsBytesSync(_bytes(1, 30));
    });

    test('a_staging_directory_that_is_a_link_is_never_used', () async {
      final linked = Link('${root.path}/linked')..createSync(outside.path);
      final unsafe = StagedCopies(Directory(linked.path), deviceId: 'dev-1');
      await pass();
      final r = await rowOf(_key(1));
      final item = StagedBackupItem(
        key: _key(1),
        uploadName: 'x.jpg',
        staged: (await copies.find(r))!.resource,
      );

      await expectLater(
        unsafe.accept(item),
        throwsA(isA<StagedCopiesUnsafe>()),
      );
      await expectLater(unsafe.find(r), throwsA(isA<StagedCopiesUnsafe>()));
      await expectLater(
        unsafe.discard(_key(1), r.blake3!),
        throwsA(isA<StagedCopiesUnsafe>()),
      );
      await expectLater(unsafe.livePaths(), throwsA(isA<StagedCopiesUnsafe>()));
      expect(outside.listSync().map((e) => e.path), [secret.path]);
      expect(secret.readAsBytesSync(), _bytes(1, 30));
    });

    for (final suffix in ['/', '//', '/.', '/./']) {
      final spelled = suffix.replaceAll('/', 's').replaceAll('.', 'dot');

      test('a_staging_directory_link_spelled_with_${spelled}_is_never_used', () async {
        await pass();
        final r = await rowOf(_key(1));
        final item = StagedBackupItem(
          key: _key(1),
          uploadName: 'x.jpg',
          staged: (await copies.find(r))!.resource,
        );
        // Decoys under the very names the real directory would use, outside it.
        final decoy = File('${outside.path}/${copyOf(r).uri.pathSegments.last}')
          ..writeAsBytesSync(_bytes(1, 30));
        final decoyName = File('${decoy.path}.name')
          ..writeAsStringSync('{"name": "decoy.jpg"}');
        final linked = Link('${root.path}/linked')..createSync(outside.path);
        final unsafe = StagedCopies(
          Directory('${linked.path}$suffix'),
          deviceId: 'dev-1',
        );
        final before = outside.listSync().map((e) => e.path).toSet();

        await expectLater(
          unsafe.accept(item),
          throwsA(isA<StagedCopiesUnsafe>()),
        );
        await expectLater(unsafe.find(r), throwsA(isA<StagedCopiesUnsafe>()));
        await expectLater(
          unsafe.discard(_key(1), r.blake3!),
          throwsA(isA<StagedCopiesUnsafe>()),
        );
        await expectLater(
          unsafe.livePaths(),
          throwsA(isA<StagedCopiesUnsafe>()),
        );

        expect(outside.listSync().map((e) => e.path).toSet(), before);
        expect(decoy.readAsBytesSync(), _bytes(1, 30));
        expect(decoyName.existsSync(), isTrue);
        expect(
          copyOf(r).existsSync(),
          isTrue,
          reason: 'the item is still held',
        );
      });

      test(
        'a_real_staging_directory_spelled_with_${spelled}_is_used_as_usual',
        () async {
          await pass();
          final r = await rowOf(_key(1));
          final spelledCopies = StagedCopies(
            Directory('${staging.path}$suffix'),
            deviceId: 'dev-1',
          );

          expect((await spelledCopies.find(r))?.uploadName, isNotNull);
          expect(await spelledCopies.livePaths(), contains(copyOf(r).path));
          expect(
            spelledCopies.fileFor(_key(1), r.blake3!).path,
            copyOf(r).path,
          );

          await spelledCopies.discard(_key(1), r.blake3!);
          expect(copyOf(r).existsSync(), isFalse);
        },
      );
    }

    test(
      'a_link_in_place_of_a_copy_is_not_read_and_is_replaced_by_the_real_one',
      () async {
        await pass();
        final k = _key(1);
        final r = await rowOf(k);
        final real = copyOf(r);
        real.deleteSync();
        Link(real.path).createSync(secret.path);

        expect(await copies.find(r), isNull, reason: 'a link is not a copy');
        expect(await copies.livePaths(), isNot(contains(real.path)));

        // The same bytes arrive again; the rename replaces the link, not what it points to.
        await ledger.releaseHash(k);
        await ledger.markHashing(k);
        await pass();
        expect(FileSystemEntity.isLinkSync(real.path), isFalse);
        expect(real.readAsBytesSync(), _bytes(1, 30));
        expect(secret.readAsBytesSync(), _bytes(1, 30));
      },
    );

    test('discarding_a_link_unlinks_it_and_leaves_its_target', () async {
      await pass();
      final k = _key(1);
      final r = await rowOf(k);
      final real = copyOf(r);
      real.deleteSync();
      Link(real.path).createSync(secret.path);
      File('${real.path}.name').deleteSync();
      Link('${real.path}.name').createSync(secret.path);

      await copies.discard(k, r.blake3!);

      expect(
        FileSystemEntity.typeSync(real.path, followLinks: false),
        FileSystemEntityType.notFound,
      );
      expect(
        FileSystemEntity.typeSync('${real.path}.name', followLinks: false),
        FileSystemEntityType.notFound,
      );
      expect(secret.readAsBytesSync(), _bytes(1, 30));
    });

    test('a_link_in_place_of_the_name_file_is_not_read', () async {
      await pass();
      final r = await rowOf(_key(1));
      final name = File('${copyOf(r).path}.name')..deleteSync();
      secret.writeAsStringSync('{"name": "stolen.jpg"}');
      Link(name.path).createSync(secret.path);

      expect(await copies.find(r), isNull);
    });

    test('a_link_at_the_temporary_name_file_is_not_written_through', () async {
      await pass(
        onStaged: (item) async {
          Link('${copies.fileFor(item.key, item.staged.blake3).path}.name.tmp')
              .createSync(secret.path);
          await copies.accept(item);
        },
      );

      expect(secret.readAsBytesSync(), _bytes(1, 30));
      expect(
        (await copies.find(await rowOf(_key(1))))!.uploadName,
        'IMG_1.jpg',
      );
    });
  });
}
