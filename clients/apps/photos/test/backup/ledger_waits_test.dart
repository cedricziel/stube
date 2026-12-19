// What the ledger keeps of a server's "not before": a wait per resource and a pause for a full
// store, on a file that is closed and opened again, and when each of them ends.

import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_problem.dart' show StorageScope;

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _key = AssetKey(deviceId: 'dev-1', localId: 'IMG_1', resource: 'photo');
const _hash =
    'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262';
final _t0 = DateTime.utc(2026, 3, 1, 10);
final _until = DateTime.utc(2026, 3, 1, 11);

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Directory dir;
  late File file;
  late BackupLedger ledger;

  Future<BackupLedger> open() =>
      BackupLedger.open(NativeDatabase(file), _scope);

  Future<void> reopen() async {
    await ledger.close();
    ledger = await open();
  }

  ScannedResource scanned(DateTime modified) => ScannedResource(
    localId: 'IMG_1',
    resource: 'photo',
    modifiedAt: modified,
  );

  Future<AssetGeneration> toUploading() async {
    await ledger.recordScan('dev-1', [scanned(_t0)]);
    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: _hash, size: 42);
    await ledger.markUploading(_key);
    return (await ledger.asset(_key))!.generation!;
  }

  Future<int?> deadline() async => (await ledger.asset(_key))!.retryNotBefore;

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('ledger_waits');
    file = File('${dir.path}/ledger.sqlite');
    ledger = await open();
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'Pixel',
      createdAt: _t0,
    );
  });
  tearDown(() async {
    await ledger.close();
    dir.deleteSync(recursive: true);
  });

  group('a wait for one resource', () {
    test('survives_closing_and_opening_the_file', () async {
      final generation = await toUploading();

      expect(
        await ledger.deferItem(_key, _until, ifGeneration: generation),
        isTrue,
      );
      await reopen();

      expect(await deadline(), _until.millisecondsSinceEpoch);
      expect(
        [for (final r in await ledger.uploadQueue('dev-1')) r.retryNotBefore],
        [_until.millisecondsSinceEpoch],
      );
    });

    test('a_later_ask_replaces_an_earlier_one', () async {
      final generation = await toUploading();
      await ledger.deferItem(_key, _until, ifGeneration: generation);

      await ledger.deferItem(
        _key,
        _until.add(const Duration(hours: 1)),
        ifGeneration: generation,
      );

      expect(
        await deadline(),
        _until.add(const Duration(hours: 1)).millisecondsSinceEpoch,
      );
    });

    test('a_new_generation_does_not_inherit_it', () async {
      final generation = await toUploading();
      await ledger.deferItem(_key, _until, ifGeneration: generation);

      // The photo is edited: scanned again with another modification time.
      await ledger.recordScan('dev-1', [
        scanned(_t0.add(const Duration(minutes: 5))),
      ]);

      expect(await deadline(), isNull);
    });

    test('a_late_ask_for_a_replaced_generation_is_refused', () async {
      final old = await toUploading();
      await ledger.recordScan('dev-1', [
        scanned(_t0.add(const Duration(minutes: 5))),
      ]);
      await ledger.markHashing(_key);
      await ledger.recordHash(_key, blake3: _hash, size: 42);
      await ledger.markUploading(_key);

      final written = await ledger.deferItem(_key, _until, ifGeneration: old);

      expect(written, isFalse);
      expect(await deadline(), isNull);
    });

    test('a_row_that_is_not_the_uploaders_takes_none', () async {
      await ledger.recordScan('dev-1', [scanned(_t0)]);
      const gone = AssetGeneration(modifiedAt: 1, blake3: _hash, size: 42);

      expect(await ledger.deferItem(_key, _until, ifGeneration: gone), isFalse);
      expect(await deadline(), isNull);
    });

    test('every_change_of_state_ends_it', () async {
      Future<void> deferred() async => ledger.deferItem(
        _key,
        _until,
        ifGeneration: (await ledger.asset(_key))!.generation!,
      );

      await toUploading();
      await deferred();
      await ledger.markLinking(_key);
      expect(await deadline(), isNull, reason: 'linking');

      await deferred();
      await ledger.markDone(
        _key,
        fileId: 'stube:files:file:1',
        fileName: 'a.jpg',
      );
      expect(await deadline(), isNull, reason: 'done');

      // A failure, a release and a claim lost each start from a row that waits.
      await ledger.recordScan('dev-1', [
        scanned(_t0.add(const Duration(days: 1))),
      ]);
      await ledger.markHashing(_key);
      await ledger.recordHash(_key, blake3: _hash, size: 42);
      await ledger.markUploading(_key);
      await deferred();
      await ledger.recordFailure(_key, problem: 'read-failed');
      expect(await deadline(), isNull, reason: 'a counted failure');

      await ledger.markHashing(_key);
      await ledger.recordHash(_key, blake3: _hash, size: 42);
      await ledger.markUploading(_key);
      await deferred();
      await ledger.releaseHash(_key);
      expect(await deadline(), isNull, reason: 'a release');

      await ledger.markHashing(_key);
      await ledger.recordHash(_key, blake3: _hash, size: 42);
      await ledger.markUploading(_key);
      await ledger.markLinking(_key);
      await deferred();
      await ledger.returnToUpload(_key, problem: 'claim-lost');
      expect(await deadline(), isNull, reason: 'a claim that was lost');

      await deferred();
      await ledger.markSkipped(_key, problem: 'too-large');
      expect(await deadline(), isNull, reason: 'a skip');
    });
  });

  group('a pause for a full store', () {
    test(
      'survives_closing_and_opening_the_file_with_its_scope_and_time',
      () async {
        expect(await ledger.storagePause('dev-1'), isNull);

        await ledger.pauseForStorage(
          'dev-1',
          StorageScope.account,
          recheckAt: _until,
        );
        await reopen();

        final pause = (await ledger.storagePause('dev-1'))!;
        expect((pause.scope, pause.recheckAt), (StorageScope.account, _until));
      },
    );

    test('a_new_pause_replaces_the_old_and_clearing_ends_it', () async {
      await ledger.pauseForStorage(
        'dev-1',
        StorageScope.account,
        recheckAt: _until,
      );
      await ledger.pauseForStorage(
        'dev-1',
        StorageScope.instance,
        recheckAt: _until.add(const Duration(hours: 6)),
      );
      expect(
        (await ledger.storagePause('dev-1'))!.scope,
        StorageScope.instance,
      );

      await ledger.clearStoragePause('dev-1');
      await reopen();

      expect(await ledger.storagePause('dev-1'), isNull);
    });

    test('a_scope_this_build_does_not_know_reads_as_unknown', () async {
      await ledger.pauseForStorage(
        'dev-1',
        StorageScope.unknown,
        recheckAt: _until,
      );
      await ledger.database.customStatement(
        "UPDATE device SET storage_scope = 'something-new'",
      );

      expect((await ledger.storagePause('dev-1'))!.scope, StorageScope.unknown);
    });

    test('an_unknown_device_is_refused', () async {
      await expectLater(
        ledger.pauseForStorage(
          'dev-9',
          StorageScope.account,
          recheckAt: _until,
        ),
        throwsA(isA<LedgerUnknownDevice>()),
      );
      await expectLater(
        ledger.storagePause('dev-9'),
        throwsA(isA<LedgerUnknownDevice>()),
      );
      await expectLater(
        ledger.clearStoragePause('dev-9'),
        throwsA(isA<LedgerUnknownDevice>()),
      );
    });
  });
}
