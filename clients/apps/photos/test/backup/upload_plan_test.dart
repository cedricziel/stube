import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/library_scan.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/upload_plan.dart';
import 'package:sqlite3/sqlite3.dart';

import 'support/fake_library_source.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
final _t0 = DateTime.utc(2026, 3, 1);
final _t1 = DateTime.utc(2026, 12, 13, 23, 30);
final _t2 = DateTime.utc(2026, 12, 14, 8);
const _hash =
    'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262';
const _other =
    '0e5751c026e543b2e8ab2eb06099daa1d1e5df47778f7787faab45cdf12fe3a8';
const _plus2 = Duration(hours: 2);

Duration _at2(DateTime _) => _plus2;

LibraryAsset _asset(
  String id, {
  DateTime? modifiedAt,
  String? paired,
  String? alternate,
  String? rendition,
}) => LibraryAsset(
  localId: id,
  kind: LibraryKind.photo,
  originalName: '$id.HEIC',
  renditionName: rendition,
  modifiedAt: modifiedAt ?? _t0,
  pairedVideoName: paired,
  alternateName: alternate,
);

AssetKey _key(String id, [String resource = 'photo']) =>
    AssetKey(deviceId: 'dev-1', localId: id, resource: resource);

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Database raw;
  late BackupLedger ledger;

  Future<BackupLedger> open() => BackupLedger.open(
    NativeDatabase.opened(raw, closeUnderlyingOnClose: false),
    _scope,
  );

  setUp(() async {
    raw = sqlite3.openInMemory();
    ledger = await open();
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'iPhone',
      createdAt: _t0,
    );
  });
  tearDown(() async {
    await ledger.close();
    raw.close();
  });

  Future<void> scan(FakeLibrarySource source) =>
      scanLibrary(source, ledger, 'dev-1');

  Future<void> backUp(
    String id,
    String resource,
    String file, {
    String blake3 = _hash,
  }) async {
    final k = _key(id, resource);
    await ledger.markHashing(k);
    await ledger.recordHash(k, blake3: blake3, size: 42);
    await ledger.markUploading(k);
    await ledger.markLinking(k);
    await ledger.markDone(
      k,
      fileId: 'stube:files:file:$id:$resource',
      fileName: file,
    );
  }

  Future<void> rehash(String id, String resource, String blake3) async {
    final k = _key(id, resource);
    await ledger.markHashing(k);
    await ledger.recordHash(k, blake3: blake3, size: 42);
  }

  Future<UploadPlan> plan(LibraryAsset asset, String resource) async {
    final row = (await ledger.asset(_key(asset.localId, resource)))!;
    final r = resourcesOf(asset).firstWhere((r) => r.resource == resource);
    return uploadPlanFor(row, r, offsetAt: _at2);
  }

  String name(UploadPlan p) => (p as UploadAs).name;

  test('edited_after_backup_yields_dated_edited_name', () async {
    final before = _asset('IMG_1234');
    await scan(FakeLibrarySource([before]));
    expect(name(await _planFresh(ledger, before)), 'IMG_1234.HEIC');
    await backUp('IMG_1234', 'photo', 'IMG_1234.HEIC');

    final edited = _asset('IMG_1234', modifiedAt: _t1);
    await scan(FakeLibrarySource([edited]));
    await rehash('IMG_1234', 'photo', _other);

    expect(
      name(await plan(edited, 'photo')),
      'IMG_1234 (edited 2026-12-14).HEIC',
    );
    final row = (await ledger.asset(_key('IMG_1234')))!;
    expect(
      (row.fileId, row.fileName),
      ('stube:files:file:IMG_1234:photo', 'IMG_1234.HEIC'),
    );
  });

  test('edited_state_survives_a_late_batch_failure_and_retry', () async {
    final ids = [for (var i = 0; i < 250; i++) 'a$i'];
    await scan(FakeLibrarySource([for (final id in ids) _asset(id)]));
    raw.execute(
      "UPDATE asset SET status = 'done', blake3 = '$_hash', size = 42, "
      "file_id = 'f', file_name = 'x.HEIC', file_blake3 = '$_hash', file_size = 42",
    );

    final failing = FakeLibrarySource(
      [for (final id in ids) _asset(id, modifiedAt: _t1)],
      failure: const FormatException('boom'),
      failAfter: 230,
    );
    await expectLater(
      scanLibrary(failing, ledger, 'dev-1'),
      throwsA(isA<LibraryScanFailed>()),
    );
    // Retry with unchanged metadata: the first 200 rows were already reset.
    failing.failure = null;
    await scan(failing);

    for (final id in ['a0', 'a199', 'a200', 'a249']) {
      await rehash(id, 'photo', _other);
      final asset = _asset(id, modifiedAt: _t1);
      expect(
        name(await plan(asset, 'photo')),
        '$id (edited 2026-12-14).HEIC',
        reason: id,
      );
      expect((await ledger.asset(_key(id)))!.fileId, 'f', reason: id);
    }
  });

  test('edited_state_survives_a_reopen_before_upload', () async {
    final before = _asset('IMG_1');
    await scan(FakeLibrarySource([before]));
    await backUp('IMG_1', 'photo', 'IMG_1.HEIC');
    final edited = _asset('IMG_1', modifiedAt: _t1);
    await scan(FakeLibrarySource([edited]));

    await ledger.close();
    ledger = await open();
    await rehash('IMG_1', 'photo', _other);

    expect(name(await plan(edited, 'photo')), 'IMG_1 (edited 2026-12-14).HEIC');
    expect((await ledger.asset(_key('IMG_1')))!.fileId, isNotNull);
  });

  test('metadata_only_change_is_already_backed_up', () async {
    await scan(FakeLibrarySource([_asset('IMG_1')]));
    await backUp('IMG_1', 'photo', 'IMG_1.HEIC');
    final favourite = _asset('IMG_1', modifiedAt: _t1);
    await scan(FakeLibrarySource([favourite]));

    // Not decidable until the content has been hashed again.
    expect(await plan(favourite, 'photo'), isA<NotDecidable>());
    await rehash('IMG_1', 'photo', _hash);

    expect(await plan(favourite, 'photo'), isA<AlreadyBackedUp>());
    expect((await ledger.asset(_key('IMG_1')))!.fileId, isNotNull);
  });

  test('unchanged_alternate_of_an_edited_asset_is_already_backed_up', () async {
    final before = _asset('D1', alternate: 'D1.DNG');
    await scan(FakeLibrarySource([before]));
    await backUp('D1', 'photo', 'D1.HEIC');
    await backUp('D1', 'alternate', 'D1.DNG', blake3: _other);
    final edited = _asset('D1', alternate: 'D1.DNG', modifiedAt: _t1);
    await scan(FakeLibrarySource([edited]));

    await rehash('D1', 'photo', _hash.replaceFirst('af', 'ee'));
    await rehash('D1', 'alternate', _other);

    expect(name(await plan(edited, 'photo')), 'D1 (edited 2026-12-14).HEIC');
    expect(await plan(edited, 'alternate'), isA<AlreadyBackedUp>());
  });

  test(
    'unchanged_paired_video_of_an_edited_asset_is_already_backed_up',
    () async {
      final before = _asset('L1', paired: 'L1.MOV');
      await scan(FakeLibrarySource([before]));
      await backUp('L1', 'photo', 'L1.HEIC');
      await backUp('L1', 'paired_video', 'L1.MOV', blake3: _other);
      final edited = _asset('L1', paired: 'L1.MOV', modifiedAt: _t1);
      await scan(FakeLibrarySource([edited]));

      await rehash('L1', 'photo', _hash.replaceFirst('af', 'ee'));
      await rehash('L1', 'paired_video', _other);

      expect(name(await plan(edited, 'photo')), 'L1 (edited 2026-12-14).HEIC');
      expect(await plan(edited, 'paired_video'), isA<AlreadyBackedUp>());
    },
  );

  test('edited_name_never_stacks_on_a_previous_edited_name', () async {
    await scan(FakeLibrarySource([_asset('IMG_1')]));
    await backUp('IMG_1', 'photo', 'IMG_1.HEIC');
    final first = _asset('IMG_1', modifiedAt: _t1);
    await scan(FakeLibrarySource([first]));
    await rehash('IMG_1', 'photo', _other);
    await ledger.markUploading(_key('IMG_1'));
    await ledger.markLinking(_key('IMG_1'));
    await ledger.markDone(
      _key('IMG_1'),
      fileId: 'f2',
      fileName: name(await plan(first, 'photo')),
    );
    expect(
      (await ledger.asset(_key('IMG_1')))!.fileName,
      'IMG_1 (edited 2026-12-14).HEIC',
    );

    final second = _asset(
      'IMG_1',
      modifiedAt: _t2.add(const Duration(days: 3)),
    );
    await scan(FakeLibrarySource([second]));
    await rehash('IMG_1', 'photo', _hash.replaceFirst('af', 'ee'));

    expect(name(await plan(second, 'photo')), 'IMG_1 (edited 2026-12-17).HEIC');
  });

  test('same_day_edits_get_the_same_name', () async {
    await scan(FakeLibrarySource([_asset('IMG_1')]));
    await backUp('IMG_1', 'photo', 'IMG_1.HEIC');

    final morning = _asset('IMG_1', modifiedAt: DateTime.utc(2026, 12, 14, 6));
    await scan(FakeLibrarySource([morning]));
    await rehash('IMG_1', 'photo', _other);
    final first = name(await plan(morning, 'photo'));

    final evening = _asset('IMG_1', modifiedAt: DateTime.utc(2026, 12, 14, 19));
    await scan(FakeLibrarySource([evening]));
    await rehash('IMG_1', 'photo', _hash.replaceFirst('af', 'ee'));

    expect(name(await plan(evening, 'photo')), first);
  });
}

Future<UploadPlan> _planFresh(BackupLedger ledger, LibraryAsset asset) async {
  final row = (await ledger.asset(_key(asset.localId)))!;
  return uploadPlanFor(row, resourcesOf(asset).single, offsetAt: _at2);
}
