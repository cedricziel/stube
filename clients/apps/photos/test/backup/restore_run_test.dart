import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/phone_albums.dart';
import 'package:photos/backup/restore_check.dart';
import 'package:photos/backup/restore_run.dart';

const _file = 'stube:files:file:00000000-0000-7000-8000-000000000001';
const _other = 'stube:files:file:00000000-0000-7000-8000-000000000002';

base class _Library implements LibrarySource {
  _Library(this.granted);

  final LibraryAccess granted;

  @override
  Future<LibraryAccess> access() async => granted;

  @override
  Stream<LibraryAsset> assets() => Stream.fromIterable([
    for (final day in [1, 9])
      LibraryAsset(
        localId: 'p$day',
        kind: LibraryKind.photo,
        originalName: 'IMG_$day.jpg',
        modifiedAt: DateTime.utc(2026, 1, day),
        takenAt: DateTime.utc(2026, 1, day),
      ),
  ]);

  @override
  Stream<List<int>> open(String localId, String resource) =>
      const Stream.empty();
}

/// A library with one ticked shared album, of which [albums] says what the phone lists.
final class _Sharing extends _Library implements SharedAlbumSource {
  _Sharing(super.granted, {required this.albums});

  final List<LibraryAlbum> albums;

  @override
  Future<List<LibraryAlbum>> sharedAlbums() async => albums;

  @override
  Stream<LibraryListing> sharedListing(Set<String> albumIds) => albums.isEmpty
      ? const Stream.empty()
      : Stream.value(
          LibraryListing.of(
            LibraryAsset(
              localId: 's1',
              kind: LibraryKind.photo,
              originalName: 'IMG_S1.jpg',
              modifiedAt: DateTime.utc(2026, 1, 9),
              takenAt: DateTime.utc(2026, 1, 9),
            ),
          ),
        );
}

void main() {
  const trip = LibraryAlbum(id: 'trip', name: 'Trip', count: 1);

  ServerRestoredFiles server({
    String? household = 'h1',
    List<List<String>>? asked,
  }) => ServerRestoredFiles(
    household: 'h1',
    currentHousehold: () async => household,
    existing: (ids) async {
      asked?.add(ids);
      return (exists: {_file}, gone: {_other});
    },
  );

  test('the_server_is_asked_in_the_household_the_upload_went_to', () async {
    final asked = <List<String>>[];

    for (final household in ['h2', null]) {
      final told = await server(
        household: household,
        asked: asked,
      ).states([_file, _other]);
      expect(told, isEmpty);
    }

    expect(asked, isEmpty);
  });

  test('an_id_the_server_could_not_take_is_left_out', () async {
    final asked = <List<String>>[];

    final told = await server(asked: asked).states([_file, _other, 'broken']);

    expect(asked.single, [_file, _other]);
    expect(told, {_file: ServerFile.exists, _other: ServerFile.gone});
  });

  test('what_the_phone_holds_is_more_than_what_is_covered', () async {
    final contents = await readPhoneContents(
      _Library(LibraryAccess.full),
      since: DateTime.utc(2026, 1, 5),
      includeVideos: true,
    );

    expect(contents.present, {'p1', 'p9'});
    expect(contents.covered, {'p9'});
  });

  test('a_shared_album_that_cannot_be_read_leaves_own_photos_known', () async {
    for (final library in [
      _Sharing(LibraryAccess.limited, albums: [trip]),
      _Sharing(LibraryAccess.full, albums: []),
    ]) {
      final contents = await readPhoneContents(
        library,
        sharedAlbums: {'trip'},
        includeVideos: true,
      );

      expect(contents.present, {'p1', 'p9'});
      expect(contents.covered, {'p1', 'p9'});
      expect(contents.unreadShared, {'trip'});
    }
  });

  test('a_readable_shared_album_is_on_the_phone_and_covered', () async {
    final contents = await readPhoneContents(
      _Sharing(LibraryAccess.full, albums: [trip]),
      sharedAlbums: {'trip'},
      includeVideos: true,
    );

    expect(contents.present, {'p1', 'p9', 's1'});
    expect(contents.covered, {'p1', 'p9', 's1'});
    expect(contents.unreadShared, isEmpty);
  });

  test('all_photos_checks_every_shared_album', () async {
    Future<PhoneContents> read(LibraryAccess access, List<LibraryAlbum> has) =>
        readPhoneContents(
          _Sharing(access, albums: has),
          sharedAlbums: everySharedAlbum,
          includeVideos: true,
        );

    final all = await read(LibraryAccess.full, [trip]);
    expect(all.covered, {'p1', 'p9', 's1'});
    expect(all.unreadShared, isEmpty);

    final none = await read(LibraryAccess.full, []);
    expect(none.unreadShared, isEmpty, reason: 'nothing to wait for');

    final limited = await read(LibraryAccess.limited, []);
    expect(limited.covered, {'p1', 'p9'});
    expect(limited.unreadShared, everySharedAlbum);
  });

  test('without_access_nothing_is_said_to_be_missing', () async {
    await expectLater(
      readPhoneContents(_Library(LibraryAccess.denied), includeVideos: true),
      throwsA(isA<LibraryPlatformFailed>()),
    );
  });

  test('phone_albums_are_not_judged_from_another_household', () async {
    final dir = Directory.systemTemp.createTempSync('restored-albums');
    addTearDown(() => dir.deleteSync(recursive: true));
    final record = PhoneAlbumRecord(File('${dir.path}/phone-albums.json'));
    record.file.writeAsStringSync(
      '{"version":1,"albums":{"p":{"key":"k","title":"Camera",'
      '"album":"stube:photos:album:1","gone":false,"added":[],"assets":[]}}}',
    );
    final albums = RestoredPhoneAlbums(
      record: record,
      owned: () => fail('not asked'),
      household: 'h1',
      currentHousehold: () async => 'h2',
    );

    await expectLater(albums.forgetLost(DateTime.utc(2026)), throwsStateError);
    expect(record.file.readAsStringSync(), contains('Camera'));
  });
}
