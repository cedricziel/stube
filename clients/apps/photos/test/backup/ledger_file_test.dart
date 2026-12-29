// The production ledger opener (mobile-apps 18.1c): it opens only a ledger that already exists,
// never creates, refuses links and foreign files before writing, and still lets the status
// screen's Retry failed write.

import 'dart:async';
import 'dart:io';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_status_reader.dart';
import 'package:photos/backup/ledger_file.dart';
import 'package:sqlite3/sqlite3.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _other = AccountScope(server: 'https://home.example', account: 'grace');
final _t0 = DateTime.utc(2026, 3, 1, 10);

/// A file whose path is the existing [first] for the first look and [then] afterwards: the
/// ledger vanishing between the check and the open.
class _Vanishing implements File {
  _Vanishing(this.first, this.then);
  final String first;
  final String then;
  var _asked = 0;

  @override
  String get path => _asked++ == 0 ? first : then;

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

/// The version 1 tables as that build created them: no storage or retry columns.
const _v1Tables = [
  'CREATE TABLE "device" ("id" TEXT NOT NULL, "server" TEXT NOT NULL, '
      '"account" TEXT NOT NULL, "household" TEXT NOT NULL, "name" TEXT NOT NULL, '
      '"root_folder_id" TEXT NULL, "created_at" INTEGER NOT NULL, PRIMARY KEY ("id"))',
  'CREATE TABLE "asset" ("local_id" TEXT NOT NULL, "resource" TEXT NOT NULL, '
      '"device_id" TEXT NOT NULL, "modified_at" INTEGER NOT NULL, "size" INTEGER NULL, '
      '"blake3" TEXT NULL, "status" TEXT NOT NULL, "attempts" INTEGER NOT NULL DEFAULT 0, '
      '"last_problem" TEXT NULL, "upload_url" TEXT NULL, "idem_key" TEXT NULL, '
      '"upload_blake3" TEXT NULL, "upload_size" INTEGER NULL, "file_id" TEXT NULL, '
      '"file_name" TEXT NULL, "file_blake3" TEXT NULL, "file_size" INTEGER NULL, '
      '"taken_at" INTEGER NULL, PRIMARY KEY ("device_id", "local_id", "resource"))',
  'CREATE TABLE "run" ("id" INTEGER NOT NULL, "started_at" INTEGER NULL, '
      '"ended_at" INTEGER NULL, "trigger" TEXT NULL, "uploaded" INTEGER NULL, '
      '"skipped" INTEGER NULL, "failed" INTEGER NULL, "bytes" INTEGER NULL, '
      '"stop_reason" TEXT NULL, PRIMARY KEY ("id"))',
];

/// Holds an exclusive lock on [path] in another isolate for [hold]. Returns once it is taken,
/// with a future that completes once it is released. (Same isolate would not do: a blocked read
/// would also block the unlock.)
Future<Future<void>> _lockFor(String path, Duration hold) async {
  final locked = ReceivePort();
  final released = ReceivePort();
  await Isolate.spawn((List<Object> args) {
    final db = sqlite3.open(args[2] as String)..execute('BEGIN EXCLUSIVE');
    (args[0] as SendPort).send('locked');
    sleep(args[3] as Duration);
    db
      ..execute('COMMIT')
      ..close();
    (args[1] as SendPort).send('released');
  }, <Object>[locked.sendPort, released.sendPort, path, hold]);
  await locked.first;
  locked.close();
  return released.first.whenComplete(released.close);
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Directory dir;
  late File file;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('ledger_file');
    file = File('${dir.path}/ledger.sqlite');
  });
  tearDown(() => dir.deleteSync(recursive: true));

  Future<void> seed(
    File f, {
    AccountScope scope = _scope,
    int failed = 0,
  }) async {
    final ledger = await BackupLedger.open(NativeDatabase(f), scope);
    await ledger.registerDevice(
      id: 'dev-1',
      owner: scope,
      household: 'h1',
      name: 'Phone',
      createdAt: _t0,
    );
    await ledger.recordScan('dev-1', [
      for (var i = 0; i < failed; i++)
        ScannedResource(localId: 'IMG_$i', resource: 'photo', modifiedAt: _t0),
    ]);
    for (var i = 0; i < failed; i++) {
      final key = AssetKey(
        deviceId: 'dev-1',
        localId: 'IMG_$i',
        resource: 'photo',
      );
      for (var n = 0; n < BackupLedger.maxAttempts; n++) {
        await ledger.markHashing(key);
        await ledger.recordFailure(key, problem: 'read-failed');
      }
    }
    await ledger.close();
  }

  List<String> names() => [
    for (final e in dir.listSync(followLinks: false))
      e.path.split(Platform.pathSeparator).last,
  ]..sort();

  Future<Object?> refusal(Future<BackupLedger> Function() open) async {
    try {
      await (await open()).close();
    } on Object catch (e) {
      return e;
    }
    return null;
  }

  test('opens_an_existing_ledger_and_reads_its_one_device', () async {
    await seed(file);

    final ledger = await openExistingBackupLedger(file, _scope);
    final devices = await ledger.devices();
    await ledger.close();

    expect(devices.single.id, 'dev-1');
  });

  test('retry_failed_writes_through_the_opened_ledger_and_persists', () async {
    await seed(file, failed: 2);

    final ledger = await openExistingBackupLedger(file, _scope);
    expect(await ledger.retryFailed('dev-1', includeVideos: true), 2);
    await ledger.close();

    final again = await openExistingBackupLedger(file, _scope);
    final status = await again.readStatus(
      'dev-1',
      listLimit: 10,
      includeVideos: true,
    );
    await again.close();
    expect(status.failed, 0);
    expect(status.queued, 2);
  });

  test('a_missing_file_is_absent_and_nothing_is_created', () async {
    final missing = File('${dir.path}/account/ledger.sqlite');

    expect(
      await refusal(() => openExistingBackupLedger(missing, _scope)),
      isA<BackupLedgerAbsent>(),
    );

    expect(names(), isEmpty);
  });

  test(
    'a_file_that_vanishes_while_opening_is_absent_and_not_recreated',
    () async {
      await seed(file);
      final gone = '${dir.path}/gone.sqlite';

      final result = await refusal(
        () => openExistingBackupLedger(_Vanishing(file.path, gone), _scope),
      );

      expect(result, isA<BackupLedgerAbsent>());
      expect(File(gone).existsSync(), isFalse);
      expect(names(), ['ledger.sqlite']);
    },
  );

  group('refuses', () {
    test('a_link_to_a_valid_ledger', () async {
      final real = File('${dir.path}/real.sqlite');
      await seed(real);
      Link(file.path).createSync(real.path);
      final before = real.readAsBytesSync();

      expect(
        await refusal(() => openExistingBackupLedger(file, _scope)),
        isA<BackupLedgerRefused>().having(
          (e) => e.reason,
          'reason',
          BackupLedgerRefusal.notRegularFile,
        ),
      );

      expect(real.readAsBytesSync(), before);
    });

    test('a_dangling_link_without_creating_its_target', () async {
      final target = '${dir.path}/nowhere.sqlite';
      Link(file.path).createSync(target);

      expect(
        await refusal(() => openExistingBackupLedger(file, _scope)),
        isA<BackupLedgerRefused>().having(
          (e) => e.reason,
          'reason',
          BackupLedgerRefusal.notRegularFile,
        ),
      );

      expect(File(target).existsSync(), isFalse);
    });

    test('a_folder_in_the_ledgers_place', () async {
      Directory(file.path).createSync();

      expect(
        await refusal(() => openExistingBackupLedger(file, _scope)),
        isA<BackupLedgerRefused>().having(
          (e) => e.reason,
          'reason',
          BackupLedgerRefusal.notRegularFile,
        ),
      );
    });

    test('bytes_that_are_not_a_database_and_leaves_them_alone', () async {
      final junk = Uint8List.fromList(List.generate(4096, (i) => i % 251));
      file.writeAsBytesSync(junk);

      expect(
        await refusal(() => openExistingBackupLedger(file, _scope)),
        isA<BackupLedgerRefused>().having(
          (e) => e.reason,
          'reason',
          BackupLedgerRefusal.malformed,
        ),
      );

      expect(file.readAsBytesSync(), junk);
      expect(names(), ['ledger.sqlite']);
    });

    test('an_empty_file_without_turning_it_into_a_ledger', () async {
      file.writeAsBytesSync(const []);

      expect(
        await refusal(() => openExistingBackupLedger(file, _scope)),
        isA<BackupLedgerRefused>().having(
          (e) => e.reason,
          'reason',
          BackupLedgerRefusal.notALedger,
        ),
      );

      expect(file.lengthSync(), 0);
      expect(names(), ['ledger.sqlite']);
    });

    test('a_foreign_database_and_does_not_write_to_it', () async {
      sqlite3.open(file.path)
        ..execute('CREATE TABLE notes (id INTEGER, body TEXT)')
        ..execute("INSERT INTO notes VALUES (1, 'x')")
        ..close();
      final before = file.readAsBytesSync();

      expect(
        await refusal(() => openExistingBackupLedger(file, _scope)),
        isA<BackupLedgerRefused>().having(
          (e) => e.reason,
          'reason',
          BackupLedgerRefusal.notALedger,
        ),
      );

      expect(file.readAsBytesSync(), before);
    });

    test('a_database_with_a_ledger_version_but_no_ledger_tables', () async {
      sqlite3.open(file.path)
        ..execute('CREATE TABLE notes (id INTEGER)')
        ..execute('PRAGMA user_version = 2')
        ..close();
      final before = file.readAsBytesSync();

      expect(
        await refusal(() => openExistingBackupLedger(file, _scope)),
        isA<BackupLedgerRefused>().having(
          (e) => e.reason,
          'reason',
          BackupLedgerRefusal.notALedger,
        ),
      );

      expect(file.readAsBytesSync(), before);
    });

    test('a_database_with_no_schema_version', () async {
      sqlite3.open(file.path)
        ..execute('CREATE TABLE device (id TEXT)')
        ..execute('CREATE TABLE asset (id TEXT)')
        ..execute('CREATE TABLE run (id TEXT)')
        ..close();
      final before = file.readAsBytesSync();

      expect(
        await refusal(() => openExistingBackupLedger(file, _scope)),
        isA<BackupLedgerRefused>().having(
          (e) => e.reason,
          'reason',
          BackupLedgerRefusal.notALedger,
        ),
      );

      expect(file.readAsBytesSync(), before);
    });

    test('another_accounts_ledger_unchanged', () async {
      await seed(file, scope: _other, failed: 1);
      final before = file.readAsBytesSync();

      expect(
        await refusal(() => openExistingBackupLedger(file, _scope)),
        isA<LedgerScopeMismatch>(),
      );

      expect(file.readAsBytesSync(), before);
    });

    test('a_ledger_from_a_newer_app_unchanged', () async {
      await seed(file);
      sqlite3.open(file.path)
        ..execute('PRAGMA user_version = 99')
        ..close();
      final before = file.readAsBytesSync();

      expect(
        await refusal(() => openExistingBackupLedger(file, _scope)),
        isA<LedgerSchemaTooNew>().having((e) => e.found, 'found', 99),
      );

      expect(file.readAsBytesSync(), before);
    });
  });

  group('a version 1 file of another scope', () {
    const v1 = _v1Tables;

    void v1File(AccountScope owner) {
      final raw = sqlite3.open(file.path);
      for (final ddl in v1) {
        raw.execute(ddl);
      }
      raw
        ..execute('INSERT INTO device VALUES (?, ?, ?, ?, ?, NULL, 5)', [
          'dev-1',
          owner.server,
          owner.account,
          'h1',
          'Pixel',
        ])
        ..execute('PRAGMA user_version = 1')
        ..close();
    }

    List<String> columns() {
      final raw = sqlite3.open(file.path, mode: OpenMode.readOnly);
      final names = [
        for (final r in raw.select('PRAGMA table_info(device)')) r['name'],
      ];
      final version = raw.select('PRAGMA user_version').single.values.first;
      raw.close();
      return [...names.cast<String>(), 'v$version'];
    }

    for (final (label, owner) in [
      ('another_account', _other),
      (
        'the_same_account_on_another_server',
        const AccountScope(server: 'https://other.example', account: 'ada'),
      ),
    ]) {
      test('is_refused_before_it_is_migrated_$label', () async {
        v1File(owner);
        final before = file.readAsBytesSync();

        expect(
          await refusal(() => openExistingBackupLedger(file, _scope)),
          isA<LedgerScopeMismatch>(),
        );

        expect(file.readAsBytesSync(), before);
        expect(columns(), isNot(contains('storage_scope')));
        expect(columns().last, 'v1');
        expect(names(), ['ledger.sqlite']);
      });
    }

    test('its_own_version_1_ledger_is_still_migrated', () async {
      v1File(_scope);

      final ledger = await openExistingBackupLedger(file, _scope);
      final device = (await ledger.devices()).single;
      await ledger.close();

      expect(device.id, 'dev-1');
      expect(columns(), contains('storage_scope'));
      expect(columns().last, 'v4');
    });
  });

  group('contention', () {
    test('a_brief_lock_is_waited_out_without_blocking_the_app', () async {
      await seed(file);
      final released = await _lockFor(
        file.path,
        const Duration(milliseconds: 300),
      );
      var ticks = 0;
      final ticker = Timer.periodic(
        const Duration(milliseconds: 10),
        (_) => ticks++,
      );

      final ledger = await openExistingBackupLedger(
        file,
        _scope,
        patience: const Duration(seconds: 5),
      );
      ticker.cancel();
      final devices = await ledger.devices();
      await ledger.close();
      await released;

      expect(devices, hasLength(1));
      expect(ticks, greaterThan(3), reason: 'the event loop kept running');
    });

    test('a_lock_that_lasts_fails_safely_as_busy_not_as_damage', () async {
      await seed(file, failed: 1);
      final released = await _lockFor(
        file.path,
        const Duration(milliseconds: 2500),
      );
      final clock = Stopwatch()..start();

      final result = await refusal(
        () => openExistingBackupLedger(
          file,
          _scope,
          patience: const Duration(milliseconds: 300),
        ),
      );
      final waited = clock.elapsed;
      await released;

      expect(result, isA<BackupLedgerBusy>());
      expect(waited, lessThan(const Duration(milliseconds: 2000)));
      final again = await openExistingBackupLedger(file, _scope);
      expect((await again.devices()).single.id, 'dev-1');
      await again.close();
    });

    test(
      'an_older_foreign_file_stays_untouched_while_locked_and_after',
      () async {
        final raw = sqlite3.open(file.path);
        for (final ddl in _v1Tables) {
          raw.execute(ddl);
        }
        raw
          ..execute(
            "INSERT INTO device VALUES ('dev-1','https://other.example','ada','h1','Pixel',NULL,5)",
          )
          ..execute('PRAGMA user_version = 1')
          ..close();
        final before = file.readAsBytesSync();
        final released = await _lockFor(
          file.path,
          const Duration(milliseconds: 600),
        );

        final locked = await refusal(
          () => openExistingBackupLedger(
            file,
            _scope,
            patience: const Duration(milliseconds: 100),
          ),
        );
        await released;
        final later = await refusal(
          () => openExistingBackupLedger(file, _scope),
        );

        expect(locked, isA<BackupLedgerBusy>());
        expect(later, isA<LedgerScopeMismatch>());
        expect(file.readAsBytesSync(), before);
      },
    );

    test('a_busy_ledger_reads_as_unreadable_and_not_as_not_set_up', () async {
      await seed(file);
      final released = await _lockFor(
        file.path,
        const Duration(milliseconds: 600),
      );

      final result = await resolveBackupEnrollment(
        durable: dir,
        scope: _scope,
        openLedger: (f, s) =>
            openExistingBackupLedger(f, s, patience: Duration.zero),
      );
      await released;

      expect(
        result,
        isA<BackupEnrollmentUnresolved>().having(
          (r) => r.reason,
          'reason',
          BackupEnrollmentProblem.unreadable,
        ),
      );
    });
  });

  test('a_version_1_ledger_is_upgraded_in_place_with_its_rows_kept', () async {
    await seed(file, failed: 1);
    final raw = sqlite3.open(file.path)
      ..execute('ALTER TABLE device DROP COLUMN storage_scope')
      ..execute('ALTER TABLE device DROP COLUMN storage_recheck_at')
      ..execute('ALTER TABLE asset DROP COLUMN retry_not_before')
      ..execute('PRAGMA user_version = 1');
    raw.close();

    final ledger = await openExistingBackupLedger(file, _scope);
    final device = (await ledger.devices()).single;
    final version =
        (await ledger.database.customSelect('PRAGMA user_version').getSingle())
            .data['user_version'];
    final retried = await ledger.retryFailed('dev-1', includeVideos: true);
    await ledger.close();

    expect(device.id, 'dev-1');
    expect(version, 4);
    expect(retried, 1);
  });

  test('resolving_through_it_reads_not_set_up_for_a_missing_ledger', () async {
    final durable = Directory('${dir.path}/account');

    final result = await resolveBackupEnrollment(
      durable: durable,
      scope: _scope,
      openLedger: openExistingBackupLedger,
    );

    expect(result, isA<BackupNotEnrolled>());
    expect(durable.existsSync(), isFalse);
  });

  test('resolving_a_link_is_unreadable_not_set_up_and_not_followed', () async {
    final real = File('${dir.path}/real.sqlite');
    await seed(real);
    Link('${dir.path}/ledger.sqlite').createSync(real.path);

    final result = await resolveBackupEnrollment(
      durable: dir,
      scope: _scope,
      openLedger: openExistingBackupLedger,
    );

    expect(
      result,
      isA<BackupEnrollmentUnresolved>().having(
        (r) => r.reason,
        'reason',
        BackupEnrollmentProblem.unreadable,
      ),
    );
  });

  test('resolving_a_dangling_link_is_unreadable_not_set_up', () async {
    Link('${dir.path}/ledger.sqlite').createSync('${dir.path}/nowhere.sqlite');

    final result = await resolveBackupEnrollment(
      durable: dir,
      scope: _scope,
      openLedger: openExistingBackupLedger,
    );

    expect(
      result,
      isA<BackupEnrollmentUnresolved>().having(
        (r) => r.reason,
        'reason',
        BackupEnrollmentProblem.unreadable,
      ),
    );
    expect(File('${dir.path}/nowhere.sqlite').existsSync(), isFalse);
  });

  test('resolving_a_vanishing_file_is_not_set_up', () async {
    await seed(file);

    final result = await resolveBackupEnrollment(
      durable: dir,
      scope: _scope,
      openLedger: (f, s) async => throw const BackupLedgerAbsent(),
    );

    expect(result, isA<BackupNotEnrolled>());
  });
}
