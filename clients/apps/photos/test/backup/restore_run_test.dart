import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/restore_check.dart';
import 'package:photos/backup/restore_run.dart';

const _file = 'stube:files:file:00000000-0000-7000-8000-000000000001';
const _other = 'stube:files:file:00000000-0000-7000-8000-000000000002';

final class _Library implements LibrarySource {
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

void main() {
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

  test('without_access_nothing_is_said_to_be_missing', () async {
    await expectLater(
      readPhoneContents(_Library(LibraryAccess.denied), includeVideos: true),
      throwsA(isA<LibraryPlatformFailed>()),
    );
  });
}
