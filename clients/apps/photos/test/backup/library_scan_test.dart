import 'package:drift/drift.dart'
    show ApplyInterceptor, QueryExecutor, QueryInterceptor, driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/library_scan.dart';
import 'package:photos/backup/library_source.dart';

import 'support/fake_library_source.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
final _t0 = DateTime.utc(2026, 3, 1);

LibraryAsset _asset(
  String id, {
  DateTime? modifiedAt,
  String? name,
  String? paired,
  LibraryKind kind = LibraryKind.photo,
}) => LibraryAsset(
  localId: id,
  kind: kind,
  originalName: name ?? '$id.HEIC',
  modifiedAt: modifiedAt ?? _t0,
  takenAt: DateTime.utc(2026, 2, 28),
  pairedVideoName: paired,
);

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupLedger ledger;

  Future<ScanOutcome> scan(FakeLibrarySource source) =>
      scanLibrary(source, ledger, 'dev-1');

  Future<List<String>> ledgerOrder() async => [
    for (final r
        in await ledger.database
            .customSelect('SELECT local_id, resource FROM asset ORDER BY rowid')
            .get())
      '${r.data['local_id']}:${r.data['resource']}',
  ];

  Future<int> rowCount() async =>
      (await ledger.database
                  .customSelect('SELECT count(*) AS n FROM asset')
                  .getSingle())
              .data['n']!
          as int;

  AssetKey key(String id, [String resource = 'photo']) =>
      AssetKey(deviceId: 'dev-1', localId: id, resource: resource);

  setUp(() async {
    ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'iPhone',
      createdAt: _t0,
    );
  });
  tearDown(() => ledger.close());

  Future<void> backUp(String id, {String resource = 'photo'}) async {
    final k = key(id, resource);
    await ledger.markHashing(k);
    await ledger.recordHash(k, blake3: 'a' * 64, size: 1);
    await ledger.markUploading(k);
    await ledger.markLinking(k);
    await ledger.markDone(
      k,
      fileId: 'stube:files:file:$id',
      fileName: '$id.HEIC',
    );
  }

  group('countNotRecorded', () {
    Future<int?> count(
      List<LibraryAsset> assets, {
      bool Function()? cancelled,
    }) => countNotRecorded(
      FakeLibrarySource(assets),
      ledger,
      'dev-1',
      includeVideos: true,
      cancelled: cancelled,
    );
    final later = _t0.add(const Duration(days: 1));

    test(
      'counts an item without a row, and a backed up one that changed',
      () async {
        await scan(FakeLibrarySource([_asset('a'), _asset('b')]));
        await backUp('a');
        await backUp('b');

        expect(await count([_asset('a'), _asset('b')]), 0);
        expect(
          await count([
            _asset('a', modifiedAt: later),
            _asset('b'),
            _asset('c'),
          ]),
          2,
        );
      },
    );

    test('leaves an item the screen already lists to that list', () async {
      await scan(FakeLibrarySource([_asset('failed'), _asset('left')]));
      await ledger.markHashing(key('failed'));
      await ledger.recordFailure(key('failed'), problem: 'read-failed');
      await ledger.markSkipped(key('left'), problem: 'payload-too-large');

      // Edited since the run saw them, and still not counted twice.
      expect(
        await count([
          _asset('failed', modifiedAt: later),
          _asset('left', modifiedAt: later),
        ]),
        0,
      );
    });

    test('looks rows up a batch at a time', () async {
      final many = [for (var i = 0; i < 450; i++) _asset('a$i')];
      await scan(FakeLibrarySource(many.sublist(0, 440)));
      for (var i = 0; i < 440; i++) {
        await backUp('a$i');
      }

      expect(await count(many), 10);
    });

    test('a cancelled count answers nothing and reads no further', () async {
      var asked = 0;

      expect(
        await count([
          _asset('a'),
          _asset('b'),
          _asset('c'),
        ], cancelled: () => ++asked > 1),
        isNull,
      );
      expect(asked, 2);
    });
  });

  test('scan_enumerates_newest_first', () async {
    final source = FakeLibrarySource([
      _asset('c', paired: 'c.MOV'),
      _asset('b'),
      _asset('a'),
    ]);
    final outcome = await scan(source) as ScanCompleted;

    expect(await ledgerOrder(), [
      'c:photo',
      'c:paired_video',
      'b:photo',
      'a:photo',
    ]);
    expect(outcome.summary.added, 4);
    expect(outcome.assets, 3);
  });

  test('unchanged_done_asset_is_not_read', () async {
    final source = FakeLibrarySource([_asset('a')]);
    await scan(source);
    await backUp('a');
    final before = await ledger.asset(key('a'));

    final outcome = await scan(source) as ScanCompleted;

    expect(source.opens, 0);
    expect(outcome.summary.unchanged, 1);
    expect(await ledger.asset(key('a')), before);
  });

  test('denied_access_scans_nothing_and_writes_nothing', () async {
    for (final level in [
      LibraryAccess.denied,
      LibraryAccess.restricted,
      LibraryAccess.notDetermined,
    ]) {
      final source = FakeLibrarySource([_asset('a')], level: level);
      final outcome = await scan(source);

      expect(outcome, isA<ScanNoAccess>());
      expect((outcome as ScanNoAccess).access, level);
      expect(source.enumerations, 0, reason: '$level');
      expect(await rowCount(), 0, reason: '$level');
    }
  });

  test('limited_access_scans_only_selected_items_and_reports_count', () async {
    final source = FakeLibrarySource([
      _asset('b'),
      _asset('a'),
    ], level: LibraryAccess.limited);
    final outcome = await scan(source) as ScanCompleted;

    expect(outcome.access, LibraryAccess.limited);
    expect(outcome.selectedItems, 2);
    expect(await ledgerOrder(), ['b:photo', 'a:photo']);

    final full = await scan(FakeLibrarySource([_asset('a')])) as ScanCompleted;
    expect(full.selectedItems, isNull);
  });

  test('narrowed_access_keeps_ledger_rows', () async {
    await scan(FakeLibrarySource([_asset('c'), _asset('b'), _asset('a')]));
    await backUp('b');
    final before = [
      for (final id in ['a', 'b', 'c']) await ledger.asset(key(id)),
    ];

    await scan(FakeLibrarySource([_asset('a')], level: LibraryAccess.limited));
    await scan(FakeLibrarySource([_asset('a')], level: LibraryAccess.denied));

    expect(await rowCount(), 3);
    expect([
      for (final id in ['a', 'b', 'c']) await ledger.asset(key(id)),
    ], before);
  });

  test('a_platform_failure_keeps_the_cause_type_of_what_was_thrown', () async {
    Object? thrown;
    try {
      await scan(
        FakeLibrarySource([
          _asset('a'),
        ], failure: const LibraryPlatformFailed('PlatformException')),
      );
    } on Object catch (e) {
      thrown = e;
    }
    expect(thrown, isA<LibraryScanFailed>());
    expect((thrown! as LibraryScanFailed).causeType, 'PlatformException');
  });

  test('library_errors_name_no_local_id_or_file_name', () async {
    const secret = 'sentinel-local-id/sentinel-name.HEIC';
    final failures = <Object>[
      FormatException(secret),
      ArgumentError.value(secret),
    ];
    for (final failure in failures) {
      Object? thrown;
      try {
        await scan(FakeLibrarySource([_asset('a')], failure: failure));
      } on Object catch (e) {
        thrown = e;
      }
      expect(thrown, isA<LibraryScanFailed>());
      expect('$thrown', isNot(contains('sentinel')));
      expect(
        (thrown! as LibraryScanFailed).causeType,
        failure.runtimeType.toString(),
      );
    }

    // A failing access query maps the same way, and an invalid asset built by
    // the source too.
    final failing = FakeLibrarySource(
      const [],
      accessFailure: const FormatException('sentinel-local-id'),
    );
    final access = await scanLibrary(
      failing,
      ledger,
      'dev-1',
    ).then<Object?>((_) => null, onError: (Object e) => e);
    expect(access, isA<LibraryScanFailed>());
    expect('$access', isNot(contains('sentinel')));
    expect(
      () => LibraryAsset(
        localId: '',
        kind: LibraryKind.photo,
        originalName: 'sentinel-name.HEIC',
        modifiedAt: _t0,
      ),
      throwsA(
        isA<ArgumentError>().having(
          (e) => '$e',
          'text',
          isNot(contains('sentinel')),
        ),
      ),
    );
    expect(await rowCount(), 0);
  });

  // The scan makes no ledger reads of its own: recordScan itself reads one row
  // per resource, and nothing more is read on top of that.
  test('scan_adds_no_ledger_reads_beyond_record_scan', () async {
    final selects = _CountingInterceptor();
    final counted = await BackupLedger.open(
      NativeDatabase.memory().interceptWith(selects),
      _scope,
    );
    addTearDown(counted.close);
    await counted.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'iPhone',
      createdAt: _t0,
    );
    final source = FakeLibrarySource([
      for (var i = 0; i < 5; i++) _asset('a$i', paired: 'a$i.MOV'),
    ]);

    await scanLibrary(source, counted, 'dev-1');
    expect(
      selects.assetSelects,
      10,
      reason: 'one per resource, from recordScan',
    );
    selects.assetSelects = 0;
    await scanLibrary(source, counted, 'dev-1');
    expect(selects.assetSelects, 10);
  });

  test('a_mid_stream_failure_names_no_local_id_or_file_name', () async {
    const local = 'sentinel-local-id';
    final source = FakeLibrarySource(
      [
        for (var i = 0; i < 250; i++)
          _asset('$local-$i', name: 'sentinel-name-$i.HEIC'),
      ],
      failure: FormatException(
        '$local sentinel-name-3.HEIC /private/var/sentinel-path',
      ),
      failAfter: 230,
    );

    Object? thrown;
    try {
      await scan(source);
    } on Object catch (e) {
      thrown = e;
    }

    expect(thrown, isA<LibraryScanFailed>());
    expect('$thrown', 'LibraryScanFailed');
    expect((thrown! as LibraryScanFailed).causeType, 'FormatException');
    // The first batch was committed before the failure; no row is half-written.
    expect(await rowCount(), 200);
  });

  test('ledger_refusals_pass_through_the_scan_unchanged', () async {
    final missing = scanLibrary(
      FakeLibrarySource([_asset('a')]),
      ledger,
      'dev-9',
    );
    await expectLater(missing, throwsA(isA<LedgerUnknownDevice>()));
  });
}

final class _CountingInterceptor extends QueryInterceptor {
  int assetSelects = 0;

  @override
  Future<List<Map<String, Object?>>> runSelect(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) {
    if (statement.contains('FROM "asset"')) assetSelects++;
    return super.runSelect(executor, statement, args);
  }
}
