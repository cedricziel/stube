import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/phone_albums.dart';
import 'package:photos/backup/restore_check.dart';
import 'package:photos/backup/restore_run.dart';

const _scope = AccountScope(server: 'https://example.invalid', account: 'a1');
const _device = 'dev-1';

final _backup = DateTime.utc(2026, 6, 10, 12);
final _marker = RestoreMarker(id: 'r1', backupTakenAt: _backup);

/// A Files id as the server makes one at [at].
String fileId(DateTime at, [int n = 0]) {
  final ms = at.millisecondsSinceEpoch.toRadixString(16).padLeft(12, '0');
  return 'stube:files:file:${ms.substring(0, 8)}-${ms.substring(8)}'
      '-7000-8000-${n.toRadixString(16).padLeft(12, '0')}';
}

final _after = _backup.add(const Duration(hours: 1));
final _before = _backup.subtract(const Duration(days: 3));

final class _Server implements RestoredFiles {
  _Server({this.answer = ServerFile.gone});

  ServerFile answer;
  final Map<String, ServerFile> states_ = {};
  final List<List<String>> asked = [];

  /// Batches from this one on fail.
  int? failFrom;

  /// Runs once, while the first question is under way.
  Future<void> Function()? meanwhile;

  @override
  Future<Map<String, ServerFile>> states(List<String> ids) async {
    if (failFrom != null && asked.length >= failFrom!) {
      throw const SocketException('offline');
    }
    asked.add(ids);
    final during = meanwhile;
    meanwhile = null;
    await during?.call();
    return {for (final id in ids) id: states_[id] ?? answer};
  }
}

final class _Albums implements RestoredAlbums {
  final unsentIds = <String>{};
  final asked = <DateTime>[];
  var fails = false;

  @override
  Future<void> unsent(Set<String> localIds) async => unsentIds.addAll(localIds);

  @override
  Future<void> forgetLost(DateTime backupTaken) async {
    if (fails) throw const SocketException('offline');
    asked.add(backupTaken);
  }
}

final class _Stube implements PhoneAlbumRemote {
  final inAlbum = <String>{};
  var assetsOf = {'h1': 'a1'};

  @override
  Future<Set<String>> ownedIds() async => {'album-1'};

  @override
  Future<Set<String>> ownedTitles() async => {};

  @override
  Future<String> create(String title, {required String key}) async => 'album-1';

  @override
  Future<Map<String, String>> lookup(List<String> blake3) async => {
    for (final hash in blake3) hash: ?assetsOf[hash],
  };

  @override
  Future<Set<String>?> add(String albumId, List<String> assetIds) async {
    inAlbum.addAll(assetIds);
    return assetIds.toSet();
  }
}

void main() {
  late BackupLedger ledger;
  late Directory durable;
  late RestoreCheck check;

  setUp(() async {
    ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
    await ledger.registerDevice(
      id: _device,
      owner: _scope,
      household: 'h1',
      name: 'iPhone',
      createdAt: _before,
    );
    durable = Directory.systemTemp.createTempSync('restore-check');
    check = RestoreCheck.of(durable, ledger: ledger, deviceId: _device);
  });
  tearDown(() async {
    await ledger.close();
    durable.deleteSync(recursive: true);
  });

  AssetKey key(String local, [String resource = 'photo']) =>
      AssetKey(deviceId: _device, localId: local, resource: resource);

  Future<void> backedUp(
    String local,
    String file, {
    String resource = 'photo',
    Set<String> shared = const {},
  }) async {
    await ledger.recordScan(_device, [
      ScannedResource(
        localId: local,
        resource: resource,
        modifiedAt: _before,
        sharedAlbums: shared,
      ),
    ]);
    final at = key(local, resource);
    await ledger.markHashing(at);
    await ledger.recordHash(at, blake3: 'aa', size: 1);
    await ledger.markLinking(at);
    await ledger.markDone(at, fileId: file, fileName: '$local.jpg');
  }

  Future<PhoneContents> Function() phone({
    Set<String> present = const {'p1', 'p2', 'p3'},
    Set<String>? covered,
    bool includeVideos = true,
    Set<String>? tickedShared,
    Set<String> unreadShared = const {},
  }) =>
      () async => PhoneContents(
        present: present,
        covered: covered ?? present,
        includeVideos: includeVideos,
        tickedShared: tickedShared,
        unreadShared: unreadShared,
      );

  test('only_files_made_after_the_backup_less_a_day_are_checked', () async {
    final inMargin = fileId(_backup.subtract(const Duration(hours: 23)), 2);
    await backedUp('p1', fileId(_before, 1));
    await backedUp('p2', inMargin);
    await backedUp('p3', fileId(_after, 3));
    final server = _Server();

    await check.note([_marker]);
    final status = await check.run(server, phone());

    expect(server.asked.expand((ids) => ids).toSet(), {
      inMargin,
      fileId(_after, 3),
    });
    expect((await ledger.asset(key('p1')))!.status, 'done');
    expect((await ledger.asset(key('p2')))!.status, 'pending');
    expect((await ledger.asset(key('p3')))!.fileId, isNull);
    expect((status.pending, status.resent), (false, 2));
  });

  test('a_file_the_server_has_is_left_alone', () async {
    await backedUp('p1', fileId(_after));

    await check.note([_marker]);
    final status = await check.run(
      _Server(answer: ServerFile.exists),
      () => fail('nothing is gone, so the phone is not listed'),
    );

    expect((await ledger.asset(key('p1')))!.status, 'done');
    expect((status.pending, status.resent), (false, 0));
  });

  test('a_checked_restore_is_not_checked_again', () async {
    await backedUp('p1', fileId(_after));
    await check.note([_marker]);
    await check.run(_Server(answer: ServerFile.exists), phone());

    final server = _Server();
    final again = RestoreCheck.of(durable, ledger: ledger, deviceId: _device);
    expect((await again.note([_marker])).pending, isFalse);
    await again.run(server, phone());

    expect(server.asked, isEmpty);
  });

  test('the_earliest_unseen_backup_time_decides', () async {
    await backedUp('p1', fileId(_backup.subtract(const Duration(days: 5))));
    final server = _Server(answer: ServerFile.exists);

    await check.note([
      _marker,
      RestoreMarker(
        id: 'r0',
        backupTakenAt: _backup.subtract(const Duration(days: 6)),
      ),
    ]);
    await check.run(server, phone());

    expect(server.asked, hasLength(1));
  });

  test('a_restore_noted_during_a_check_is_checked_too', () async {
    await backedUp('p1', fileId(_after));
    final later = RestoreMarker(
      id: 'r2',
      backupTakenAt: _backup.add(const Duration(days: 1)),
    );
    await check.note([_marker]);
    final server = _Server(answer: ServerFile.exists);
    server.meanwhile = () => check.note([_marker, later]);

    final first = await check.run(server, phone());

    // Asked before the second restore: it is not checked yet.
    expect(first.pending, isTrue);
    server.answer = ServerFile.gone;
    final second = await check.run(server, phone());
    expect((second.pending, second.resent), (false, 1));
  });

  test('a_server_without_the_field_changes_nothing', () async {
    await backedUp('p1', fileId(_after));

    expect((await check.note(null)).pending, isFalse);
    await check.run(_Server(), phone());

    expect((await ledger.asset(key('p1')))!.status, 'done');
  });

  test('a_failed_batch_keeps_what_was_answered', () async {
    for (var n = 0; n < 150; n++) {
      await backedUp('p$n', fileId(_after, n));
    }
    final present = {for (var n = 0; n < 150; n++) 'p$n'};
    final server = _Server()..failFrom = 1;
    await check.note([_marker]);

    await expectLater(
      check.run(server, phone(present: present)),
      throwsA(isA<SocketException>()),
    );

    expect((await ledger.asset(key('p0')))!.status, 'pending');
    expect((await ledger.asset(key('p149')))!.status, 'done');
    // Known without the server from now on.
    final reopened = RestoreCheck.of(
      durable,
      ledger: ledger,
      deviceId: _device,
    );
    expect((await reopened.status()).pending, isTrue);
  });

  test('an_interrupted_check_goes_on_where_it_stopped', () async {
    for (var n = 0; n < 250; n++) {
      await backedUp('p$n', fileId(_after, n));
    }
    final server = _Server(answer: ServerFile.exists)..failFrom = 2;
    await check.note([_marker]);
    await expectLater(
      check.run(server, phone()),
      throwsA(isA<SocketException>()),
    );

    final rest = _Server(answer: ServerFile.exists);
    final reopened = RestoreCheck.of(
      durable,
      ledger: ledger,
      deviceId: _device,
    );
    final status = await reopened.run(rest, phone());

    expect(rest.asked.expand((ids) => ids), [
      for (var n = 200; n < 250; n++) fileId(_after, n),
    ]);
    expect(status.pending, isFalse);
  });

  test('an_answer_that_is_not_told_is_never_gone', () async {
    await backedUp('p1', fileId(_after, 1));
    await backedUp('p2', fileId(_after, 2));
    final server = _Server()..states_[fileId(_after, 2)] = ServerFile.unknown;

    await check.note([_marker]);
    final status = await check.run(server, phone());

    expect((await ledger.asset(key('p1')))!.status, 'pending');
    expect((await ledger.asset(key('p2')))!.status, 'done');
    expect(status.pending, isTrue);

    server.states_[fileId(_after, 2)] = ServerFile.exists;
    final later = await check.run(server, phone());
    expect((later.pending, later.resent), (false, 1));
  });

  test('a_waiting_edit_loses_the_link_to_a_lost_file', () async {
    await backedUp('p1', fileId(_after));
    await ledger.recordScan(_device, [
      ScannedResource(localId: 'p1', resource: 'photo', modifiedAt: _after),
    ]);

    await check.note([_marker]);
    await check.run(_Server(), phone());

    final row = (await ledger.asset(key('p1')))!;
    expect((row.status, row.fileId, row.fileBlake3), ('pending', null, null));
  });

  test('a_lost_device_folder_is_forgotten_so_it_is_made_again', () async {
    final folder = fileId(_after, 7).replaceFirst(':file:', ':folder:');
    await ledger.bindRootFolder(_device, folder);
    await check.note([_marker]);

    await check.run(_Server(), phone());

    expect((await ledger.devices()).single.rootFolderId, isNull);
  });

  test('a_folder_that_was_in_the_backup_is_not_asked_about', () async {
    // Within the margin, but made before the backup: gone means someone deleted it.
    final folder = fileId(
      _backup.subtract(const Duration(hours: 1)),
      7,
    ).replaceFirst(':file:', ':folder:');
    await ledger.bindRootFolder(_device, folder);
    await check.note([_marker]);

    await check.run(_Server(), phone());

    expect((await ledger.devices()).single.rootFolderId, folder);
  });

  test('an_unticked_shared_item_is_not_called_missing', () async {
    await backedUp('s1', fileId(_after, 8), shared: {'trip'});
    await check.note([_marker]);

    final status = await check.run(
      _Server(),
      phone(present: {}, tickedShared: {'other'}),
    );

    expect((status.notCovered, status.notOnPhone), (1, 0));
  });

  test('an_unreadable_shared_album_does_not_hold_back_own_photos', () async {
    await backedUp('p1', fileId(_after, 1));
    await backedUp('s1', fileId(_after, 2), shared: {'trip'});
    await check.note([_marker]);

    final first = await check.run(
      _Server(),
      phone(present: {'p1'}, tickedShared: {'trip'}, unreadShared: {'trip'}),
    );

    expect((await ledger.asset(key('p1')))!.status, 'pending');
    expect((await ledger.asset(key('s1')))!.status, 'done');
    expect((first.pending, first.notOnPhone, first.notCovered), (true, 0, 0));

    // The album can be read again.
    final second = await check.run(
      _Server(),
      phone(present: {'p1', 's1'}, tickedShared: {'trip'}),
    );
    expect((await ledger.asset(key('s1')))!.status, 'pending');
    expect((second.pending, second.resent), (false, 2));
  });

  test(
    'a_lost_folder_is_forgotten_although_the_phone_cannot_be_read',
    () async {
      final folder = fileId(_after, 7).replaceFirst(':file:', ':folder:');
      await ledger.bindRootFolder(_device, folder);
      await backedUp('p1', fileId(_after, 1));
      await check.note([_marker]);

      await expectLater(
        check.run(
          _Server(),
          () async => throw const LibraryPlatformFailed('Unreadable'),
        ),
        throwsA(isA<LibraryPlatformFailed>()),
      );

      expect((await ledger.devices()).single.rootFolderId, isNull);
    },
  );

  test('what_cannot_be_sent_again_is_counted_until_dismissed', () async {
    await backedUp('p1', fileId(_after, 1));
    await backedUp('p2', fileId(_after, 2));
    await backedUp('p9', fileId(_after, 9));
    await backedUp('p3', fileId(_after, 3));
    await backedUp('p3', fileId(_after, 4), resource: 'paired_video');

    await check.note([_marker]);
    final status = await check.run(
      _Server(),
      phone(covered: {'p1', 'p3'}, includeVideos: false),
    );

    // p9 is not on the phone; p2 is not covered, nor is p3's paired video. p3 is one item and
    // is counted once, as the worse of its parts: its photo goes again without being counted.
    expect((status.resent, status.notOnPhone, status.notCovered), (1, 1, 2));
    expect((await ledger.asset(key('p1')))!.status, 'pending');
    // Forgotten, not left waiting: it counts as new once it is covered again.
    expect(await ledger.asset(key('p2')), isNull);
    expect(await ledger.asset(key('p9')), isNull);
    expect(await ledger.asset(key('p3', 'paired_video')), isNull);

    final reopened = RestoreCheck.of(
      durable,
      ledger: ledger,
      deviceId: _device,
    );
    expect((await reopened.status()).notOnPhone, 1);
    await reopened.dismiss();
    final after = await check.status();
    expect((after.notOnPhone, after.notCovered), (0, 0));
  });

  test('a_finished_check_is_reported_until_dismissed', () async {
    await backedUp('p1', fileId(_after));
    await check.note([_marker]);
    expect((await check.status()).report, isFalse);

    final done = await check.run(_Server(), phone());
    expect((done.report, done.resent), (true, 1));

    await check.dismiss();
    final after = await check.status();
    expect((after.report, after.resent, after.notOnPhone), (false, 0, 0));
    expect(after.restored, isTrue);
  });

  test('an_unanswered_check_says_so_until_one_is_answered', () async {
    await backedUp('p1', fileId(_after));
    await check.note([_marker]);
    final server = _Server()..failFrom = 0;

    await expectLater(check.run(server, phone()), throwsA(anything));
    expect((await check.status()).unanswered, isTrue);

    server
      ..failFrom = null
      ..answer = ServerFile.unknown;
    expect((await check.run(server, phone())).unanswered, isTrue);

    server.answer = ServerFile.exists;
    final status = await check.run(server, phone());
    expect((status.unanswered, status.pending), (false, false));
  });

  test('the_shared_album_that_holds_the_check_up_is_named', () async {
    await backedUp('p9', fileId(_after), shared: {'trip', 'other'});
    await check.note([_marker]);

    final held = await check.run(
      _Server(),
      phone(present: {}, tickedShared: {'trip'}, unreadShared: {'trip'}),
    );
    expect(held.pending, isTrue);
    expect(held.heldUpBy, {'trip'});
    expect(held.unanswered, isFalse);

    final unticked = await check.run(
      _Server(),
      phone(present: {}, tickedShared: {}),
    );
    expect(unticked.pending, isFalse);
    expect(unticked.heldUpBy, isEmpty);
  });

  test('the_phone_albums_hear_what_is_sent_again', () async {
    await backedUp('p1', fileId(_after, 1));
    await backedUp('p9', fileId(_after, 9));
    await check.note([_marker]);
    final albums = _Albums();

    await check.run(_Server(), phone(), albums: albums);

    // p9 is not on the phone: were it back, it would belong in its albums again.
    expect(albums.unsentIds, {'p1', 'p9'});
    expect(albums.asked, [_backup]);
  });

  test('a_check_waits_until_the_albums_could_be_asked_about', () async {
    await backedUp('p1', fileId(_after));
    await check.note([_marker]);
    final albums = _Albums()..fails = true;

    await expectLater(
      check.run(_Server(), phone(), albums: albums),
      throwsA(anything),
    );
    final status = await check.status();
    expect((status.pending, status.unanswered), (true, true));

    albums.fails = false;
    expect(
      (await check.run(_Server(), phone(), albums: albums)).pending,
      isFalse,
    );
  });

  test('what_is_covered_again_later_returns_to_its_album', () async {
    final record = PhoneAlbumRecord.of(durable);
    final stube = _Stube();
    Future<void> syncAlbums() =>
        PhoneAlbumSync(
          record: record,
          remote: stube,
          deviceName: 'iPhone',
          wanted: () async => true,
        ).sync(
          [
            const PhoneAlbumContents(
              id: 'camera',
              name: 'Camera',
              assetIds: {'p1'},
            ),
          ],
          {'p1': 'h1'},
        );
    await backedUp('p1', fileId(_after));
    await syncAlbums();
    // The restore lost it, from the album too.
    stube
      ..inAlbum.clear()
      ..assetsOf = {'h1': 'a9'};
    await check.note([_marker]);

    await check.run(
      _Server(),
      phone(covered: {}),
      albums: RestoredPhoneAlbums(
        record: record,
        owned: stube.ownedIds,
        household: 'h1',
        currentHousehold: () async => 'h1',
      ),
    );
    // Covered and sent again.
    await syncAlbums();

    expect(stube.inAlbum, {'a9'});
  });
}
