// iOS can hand out one shared-album item's file for another (mobile-apps A43). Such a file is
// never taken for the item it was asked for, and what earlier builds took is read again.
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_stage.dart';
import 'package:photos/backup/content_time.dart';
import 'package:photos/backup/covered_library.dart';
import 'package:photos/backup/library_source.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
final _shared = DateTime.utc(1970);
final _may = DateTime(2024, 5, 25, 19, 1, 13);
final _november = DateTime(2025, 11, 9, 11, 58, 23);

String _two(int n) => n.toString().padLeft(2, '0');

List<int> _photo(DateTime taken, [String picture = '']) => latin1.encode(
  'Exif ${taken.year}:${_two(taken.month)}:${_two(taken.day)} '
  '${_two(taken.hour)}:${_two(taken.minute)}:${_two(taken.second)} $picture',
);

List<int> _box(String type, List<int> body) => [
  ...(ByteData(4)..setUint32(0, body.length + 8)).buffer.asUint8List(),
  ...latin1.encode(type),
  ...body,
];

List<int> _movie(DateTime made, {bool long = false}) {
  final seconds = made.millisecondsSinceEpoch ~/ 1000 + 2082844800;
  final header = ByteData(28);
  if (long) {
    header
      ..setUint8(0, 1)
      ..setUint32(8, seconds);
  } else {
    header.setUint32(4, seconds);
  }
  return [
    ..._box('ftyp', latin1.encode('isom')),
    ..._box('mdat', List.filled(100, 7)),
    ..._box('moov', _box('mvhd', header.buffer.asUint8List())),
  ];
}

LibraryAsset _asset(
  String id,
  DateTime taken, {
  LibraryKind kind = LibraryKind.photo,
  String? name,
}) => LibraryAsset(
  localId: id,
  kind: kind,
  originalName: name ?? (kind == LibraryKind.video ? '$id.mp4' : '$id.HEIC'),
  modifiedAt: _shared,
  takenAt: taken,
);

final class _Library implements LibraryAlbumSource, SharedAlbumSource {
  /// The shared album, newest first.
  var trip = <LibraryAsset>[];

  /// What the phone hands out for a resource of an item.
  final bytes = <(String, String), List<int>>{};
  final opened = <(String, String)>[];

  @override
  Future<LibraryAccess> access() async => LibraryAccess.full;

  @override
  Stream<LibraryAsset> assets() => const Stream.empty();

  @override
  Future<LibraryAsset?> named(String localId) async =>
      trip.where((a) => a.localId == localId).firstOrNull;

  @override
  Stream<LibraryListing> listing() => const Stream.empty();

  @override
  Stream<List<int>> open(String localId, String resource) async* {
    opened.add((localId, resource));
    yield bytes[(localId, resource)]!;
  }

  @override
  Future<List<LibraryAlbum>> albums() async => const [];

  @override
  Future<Set<String>> assetsInAlbums(Set<String> albumIds) async => {};

  @override
  Future<List<LibraryAlbum>> sharedAlbums() async => [
    LibraryAlbum(id: 'trip', name: 'trip', count: trip.length),
  ];

  @override
  Stream<LibraryListing> sharedListing(Set<String> albumIds) =>
      Stream.fromIterable(trip.map(LibraryListing.of));
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupLedger ledger;
  late Directory folder;
  late _Library library;
  late Map<String, String> sent;
  // The name Files gave, where its own was taken.
  late Map<String, String> sentNames;
  late List<Set<String>> readAgain;

  setUp(() async {
    library = _Library();
    sent = {};
    sentNames = {};
    readAgain = [];
    folder = Directory.systemTemp.createTempSync('shared_mixup');
    ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'Phone',
      createdAt: _shared,
    );
  });
  tearDown(() async {
    await ledger.close();
    folder.deleteSync(recursive: true);
  });

  AssetKey key(String id, [String resource = 'photo']) =>
      AssetKey(deviceId: 'dev-1', localId: id, resource: resource);

  // One "Back up now", with everything handed over also sent.
  Future<StageCounts> run() async {
    sent.clear();
    final outcome = await stageBackup(
      source: coveredLibrary(library, sharedAlbums: {'trip'}),
      ledger: ledger,
      deviceId: 'dev-1',
      directory: folder,
      freeBytes: () async => 100 << 30,
      retrySharedNow: true,
      onStaged: (item) async => sent[item.key.localId] = item.uploadName,
      onUploading: (key) async {
        await ledger.markLinking(key);
        await ledger.markDone(
          key,
          fileId: 'file-${key.localId}',
          fileName: sentNames[key.localId] ?? sent[key.localId]!,
        );
      },
      onReadAgain: (ids) async => readAgain.add(ids),
    );
    return (outcome as StageFinished).counts;
  }

  void mixedUp() {
    library
      ..trip = [_asset('nov', _november), _asset('may', _may)]
      ..bytes[('nov', 'photo')] = _photo(_november)
      ..bytes[('may', 'photo')] = _photo(_november);
  }

  // What a build without the check recorded: both items hold the bytes of the later one.
  Future<void> recordedMixedUp() async {
    mixedUp();
    final rows = {'nov': _november, 'may': _may};
    await ledger.recordScan('dev-1', [
      for (final MapEntry(key: id, value: taken) in rows.entries)
        ScannedResource(
          localId: id,
          resource: 'photo',
          modifiedAt: _shared,
          takenAt: taken,
          sharedAlbums: const {'trip'},
        ),
    ]);
    // The hash the pass itself computes of the later one.
    final probe = Directory('${folder.path}/probe')..createSync();
    String? hash;
    int? size;
    final other = await BackupLedger.open(NativeDatabase.memory(), _scope);
    await other.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'Phone',
      createdAt: _shared,
    );
    await stageBackup(
      source: coveredLibrary(library, sharedAlbums: {'trip'}),
      ledger: other,
      deviceId: 'dev-1',
      directory: probe,
      freeBytes: () async => 100 << 30,
      onStaged: (item) async {
        hash ??= item.staged.blake3;
        size ??= item.staged.size;
      },
    );
    await other.close();
    for (final id in rows.keys) {
      await ledger.markHashing(key(id));
      await ledger.recordHash(key(id), blake3: hash!, size: size!);
      await ledger.markLinking(key(id));
      await ledger.markDone(key(id), fileId: 'old-$id', fileName: '$id.HEIC');
    }
    library.opened.clear();
  }

  group('another item’s file', () {
    test('is_never_backed_up_and_the_item_waits', () async {
      mixedUp();

      final counts = await run();

      expect(sent, {'nov': 'nov.HEIC'});
      expect(counts.waitingForShared, 1);
      expect(await ledger.unreadSharedIds('dev-1'), {'may'});
      expect(await ledger.mixedUpSharedIds('dev-1'), {'may'});
      expect(library.opened, hasLength(2), reason: 'a second read is no help');
      expect(folder.listSync(), hasLength(1), reason: 'the copy of nov');

      library.bytes[('may', 'photo')] = _photo(_may);
      await run();
      expect(sent, {'may': 'may.HEIC'});
      expect(await ledger.unreadSharedIds('dev-1'), isEmpty);
    });

    test('is_looked_at_again_a_day_later', () async {
      mixedUp();
      final before = DateTime.now();
      await run();

      final wait = (await ledger.asset(key('may')))!.retryNotBefore!;
      expect(
        DateTime.fromMillisecondsSinceEpoch(wait).difference(before).inHours,
        greaterThanOrEqualTo(23),
      );
    });

    test('is_judged_by_the_date_the_phone_gives_now', () async {
      mixedUp();
      library.trip = [_asset('nov', _november), _asset('may', _november)];
      await run();
      library.trip = [_asset('nov', _november), _asset('may', _may)];
      await run();

      final may = (await ledger.asset(key('may')))!;
      expect(may.takenAt, _may.millisecondsSinceEpoch);
    });

    test('of_a_video_waits_too', () async {
      library
        ..trip = [
          _asset('nov', _november, kind: LibraryKind.video),
          _asset('may', _may, kind: LibraryKind.video),
        ]
        ..bytes[('nov', 'video')] = _movie(_november)
        ..bytes[('may', 'video')] = _movie(_november);

      final counts = await run();

      expect(sent, {'nov': 'nov.mp4'});
      expect(counts.waitingForShared, 1);
    });

    test('taken_first_is_found_out_by_the_item_it_belongs_to', () async {
      mixedUp();
      library.trip = [_asset('may', _may)];
      await run();
      expect(sent.keys, ['may'], reason: 'nothing to tell it by yet');

      library.trip = [_asset('nov', _november), _asset('may', _may)];
      library.bytes[('may', 'photo')] = _photo(_may);
      await run();
      expect(sent['nov'], 'nov.HEIC');
      expect(readAgain, [
        {'may'},
      ]);
      await run();

      final may = (await ledger.asset(key('may')))!;
      final nov = (await ledger.asset(key('nov')))!;
      expect(may.status, 'done');
      expect(may.fileBlake3, isNot(nov.fileBlake3));
      expect(may.fileName, 'may.HEIC');
    });
  });

  group('the same bytes twice are taken', () {
    Future<void> expectBothSent(List<int> bytes, DateTime second) async {
      library
        ..trip = [_asset('a', _november), _asset('b', second)]
        ..bytes[('a', 'photo')] = bytes
        ..bytes[('b', 'photo')] = bytes;

      await run();

      expect(sent.keys, unorderedEquals(['a', 'b']));
    }

    test(
      'when_both_were_taken_at_the_same_time',
      () => expectBothSent(_photo(_november), _november),
    );

    test(
      'when_the_content_names_no_time',
      () => expectBothSent(latin1.encode('a picture somebody sent'), _may),
    );
  });

  // Turning Shared Albums off and on again gives every item a new id on the phone.
  group('a shared item that comes back under another id', () {
    Future<void> comeBack({
      required String as,
      required String name,
      DateTime? taken,
      List<int>? bytes,
    }) async {
      library
        ..trip = [_asset('nov', _november)]
        ..bytes[('nov', 'photo')] = _photo(_november);
      await run();
      library
        ..trip = [_asset(as, taken ?? _november, name: name)]
        ..bytes[(as, 'photo')] = bytes ?? _photo(_november);
    }

    test('keeps_its_file_and_is_not_sent_again', () async {
      await comeBack(as: 'new', name: 'nov.HEIC');

      final counts = await run();

      expect(sent, isEmpty);
      expect(counts.adopted, 1);
      final row = (await ledger.asset(key('new')))!;
      expect(row.status, 'done');
      expect(row.fileId, 'file-nov');
    });

    test('keeps_a_file_that_had_to_take_another_name', () async {
      sentNames['nov'] = 'nov (1).HEIC';
      await comeBack(as: 'new', name: 'nov.HEIC');

      await run();

      expect(sent, isEmpty);
      expect((await ledger.asset(key('new')))!.fileName, 'nov (1).HEIC');
    });

    test('is_sent_when_its_content_is_another', () async {
      await comeBack(
        as: 'new',
        name: 'nov.HEIC',
        bytes: _photo(_november, 'changed'),
      );

      await run();

      expect(sent.keys, ['new']);
    });

    test('is_sent_when_the_name_is_another', () async {
      await comeBack(as: 'new', name: 'other.HEIC');

      await run();

      expect(sent.keys, ['new']);
    });
  });

  group('what an earlier build mixed up', () {
    test('is_found', () async {
      await recordedMixedUp();

      expect(await ledger.sharedMixups('dev-1'), {'nov', 'may'});
    });

    test('is_sent_right_and_the_right_one_is_not_sent_again', () async {
      await recordedMixedUp();
      library.bytes[('may', 'photo')] = _photo(_may);
      await ledger.readSharedAgain('dev-1', {'nov', 'may'});

      final counts = await run();

      // Its own name, not one of a later edit.
      expect(sent, {'may': 'may.HEIC'});
      expect(counts.alreadyBackedUp, 1);
      expect((await ledger.asset(key('nov')))!.fileId, 'old-nov');
      expect(await ledger.sharedMixups('dev-1'), isEmpty);
    });

    test('is_no_longer_called_backed_up_while_it_stays_wrong', () async {
      await recordedMixedUp();
      // Also when the wrong one is read first.
      library.trip = library.trip.reversed.toList();
      await ledger.readSharedAgain('dev-1', {'nov', 'may'});

      await run();

      expect(sent, isEmpty);
      expect((await ledger.asset(key('nov')))!.status, 'done');
      final may = (await ledger.asset(key('may')))!;
      expect((may.status, may.fileId), ('pending', null));
    });
  });

  group('the time in the content', () {
    Future<DateTime?> timeOf(List<int> bytes) {
      final file = File('${folder.path}/content')..writeAsBytesSync(bytes);
      return contentTimeOf(file);
    }

    test('of_a_photo_is_its_earliest', () async {
      expect(
        await timeOf([..._photo(_november), ..._photo(_may)]),
        _may.toUtc(),
      );
    });

    test('of_a_video_is_its_creation', () async {
      expect(await timeOf(_movie(_may)), _may.toUtc());
      expect(await timeOf(_movie(_may, long: true)), _may.toUtc());
    });

    test('is_none_in_anything_else', () async {
      for (final bytes in [
        <int>[],
        latin1.encode('no time here'),
        latin1.encode('Exif 2024:99:00 00:00:00'),
        _movie(DateTime.utc(1970)),
        // Cut off, and a box longer than the file.
        _movie(_may).sublist(0, 130),
        [0xff, 0xff, 0xff, 0xff, ...latin1.encode('moov')],
        [0, 0, 0, 1, ...latin1.encode('moov'), ...List.filled(8, 0xff)],
      ]) {
        expect(await timeOf(bytes), isNull, reason: '$bytes');
      }
    });
  });
}
