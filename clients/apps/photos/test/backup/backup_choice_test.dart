// Saving a new choice of albums (mobile-apps 44.2, A36): the record says it, and what no earlier
// run finished outside it is dropped, only while the account's backup lock is held.
import 'dart:convert';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_choice.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/backup_run.dart';
import 'package:photos/backup/library_source.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
final _t0 = DateTime.utc(2026, 3, 1);

void main() {
  late Directory dir;
  late BackupLedger ledger;
  final discarded = <String>[];

  AssetKey key(String id) =>
      AssetKey(deviceId: 'dev-1', localId: id, resource: 'photo');

  setUp(() async {
    discarded.clear();
    dir = await Directory.systemTemp.createTemp('choice');
    ledger = await BackupLedger.open(
      NativeDatabase(File('${dir.path}/ledger.sqlite')),
      _scope,
    );
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'Pixel',
      createdAt: _t0,
    );
    await ledger.recordScan('dev-1', [
      for (final id in ['kept', 'out', 'linked'])
        ScannedResource(localId: id, resource: 'photo', modifiedAt: _t0),
    ]);
    // One that is backed up already, and one that was and is pending again after an edit.
    await ledger.markHashing(key('linked'));
    await ledger.recordHash(key('linked'), blake3: 'a' * 64, size: 1);
    await ledger.markLinking(key('linked'));
    await ledger.markDone(key('linked'), fileId: 'f1', fileName: 'a.jpg');
    await ledger.recordScan('dev-1', [
      ScannedResource(
        localId: 'linked',
        resource: 'photo',
        modifiedAt: _t0.add(const Duration(days: 1)),
      ),
    ]);
    await ledger.markHashing(key('out'));
    await ledger.recordHash(key('out'), blake3: 'b' * 64, size: 1);
    await File('${dir.path}/backup-setup.json').writeAsString(
      jsonEncode({
        'version': 1,
        'state': 'complete',
        'server': _scope.server,
        'account': _scope.account,
        'deviceId': 'dev-1',
        'deviceName': 'Pixel',
        'household': 'h1',
        'policy': {
          'cellular': 'never',
          'pauseOnBatterySaver': true,
          'onlyWhileCharging': false,
          'includeVideos': true,
        },
        'since': null,
        'confirmedAt': 0,
      }),
    );
  });
  tearDown(() async {
    await ledger.close();
    await dir.delete(recursive: true);
  });

  Future<bool> save(
    Set<String>? albums, {
    Future<Set<String>> Function(Set<String>)? assets,
  }) => saveAlbumChoice(
    durable: dir,
    scope: _scope,
    albums: albums,
    ledger: ledger,
    assetsOfAlbums: assets ?? (_) async => {'kept'},
    discard: (row) async => discarded.add(row.localId),
    wait: Duration.zero,
  );

  Future<Set<String>> rows() async => {
    for (final id in ['kept', 'out', 'linked'])
      if (await ledger.asset(key(id)) != null) id,
  };

  test('pending_rows_outside_the_selection_are_dropped', () async {
    expect(await save({'camera'}), isTrue);

    expect((await readBackupSetup(dir, _scope))!.albums, {'camera'});
    expect(await rows(), {'kept', 'linked'});
    expect(discarded, ['out']);
  });

  test('all_photos_drops_nothing', () async {
    await save({'camera'});

    expect(await save(null), isTrue);

    final setup = (await readBackupSetup(dir, _scope))!;
    expect(setup.albums, isNull);
    expect(setup.state, BackupSetupState.complete);
    expect(await rows(), {'kept', 'linked'});
  });

  test('rows_are_dropped_only_under_the_lock', () async {
    final run = (await BackupRun.tryStart(File('${dir.path}/backup.lock')))!;
    addTearDown(run.finish);

    expect(await save({'camera'}), isFalse);

    expect((await readBackupSetup(dir, _scope))!.albums, {'camera'});
    expect(await rows(), {'kept', 'out', 'linked'});
  });

  test('albums_that_cannot_be_read_drop_nothing', () async {
    final done = await save({
      'camera',
    }, assets: (_) async => throw const LibraryPlatformFailed('X'));

    expect(done, isFalse);
    expect((await readBackupSetup(dir, _scope))!.albums, {'camera'});
    expect(await rows(), {'kept', 'out', 'linked'});
  });

  test('unticking_a_shared_album_drops_what_it_left', () async {
    Future<bool> tick(Set<String>? shared) => saveAlbumChoice(
      durable: dir,
      scope: _scope,
      albums: null,
      sharedAlbums: shared,
      ledger: ledger,
      assetsOfAlbums: (_) async => {},
      assetsOfSharedAlbums: (ids) async => {
        if (ids.contains('trip')) ...{'out', 'linked'},
      },
      discard: (row) async => discarded.add(row.localId),
      wait: Duration.zero,
    );
    await tick({'trip'});
    expect(await rows(), {'kept', 'out', 'linked'});

    expect(await tick(null), isTrue);

    // The one with a Files link stays: it is the evidence of an earlier backup.
    expect(await rows(), {'kept', 'linked'});
  });

  test('shared_albums_that_cannot_be_read_drop_nothing', () async {
    final done = await saveAlbumChoice(
      durable: dir,
      scope: _scope,
      albums: {'camera'},
      sharedAlbums: {'trip'},
      ledger: ledger,
      assetsOfAlbums: (_) async => {'kept'},
      assetsOfSharedAlbums: (_) async =>
          throw const LibraryPlatformFailed('SharedAlbumsUnreadable'),
      discard: (row) async => discarded.add(row.localId),
      wait: Duration.zero,
    );

    expect(done, isFalse);
    expect(await rows(), {'kept', 'out', 'linked'});
    expect(discarded, isEmpty);
  });
}
