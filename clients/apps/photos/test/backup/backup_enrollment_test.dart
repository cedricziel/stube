import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _other = AccountScope(server: 'https://home.example', account: 'bo');
final _t0 = DateTime.utc(2026, 3, 1, 10);

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Directory durable;

  setUp(() async {
    durable = Directory(
      '${(await Directory.systemTemp.createTemp('stube-enroll')).path}/durable',
    );
  });
  tearDown(() => durable.parent.delete(recursive: true));

  File ledgerFile() => File('${durable.path}/$backupLedgerFileName');

  Future<BackupLedger> open(File file, AccountScope scope) =>
      BackupLedger.open(NativeDatabase(file), scope);

  Future<void> enrol(
    List<String> devices, {
    AccountScope scope = _scope,
  }) async {
    durable.createSync(recursive: true);
    final ledger = await open(ledgerFile(), scope);
    for (final id in devices) {
      await ledger.registerDevice(
        id: id,
        owner: scope,
        household: 'h1',
        name: 'Phone $id',
        createdAt: _t0,
      );
    }
    await ledger.close();
  }

  Future<BackupEnrollment> resolve({bool withOpener = true}) =>
      resolveBackupEnrollment(
        durable: durable,
        scope: _scope,
        openLedger: withOpener ? open : null,
      );

  group('no enrollment', () {
    test(
      'a folder that does not exist is not set up and stays absent',
      () async {
        expect(await resolve(), isA<BackupNotEnrolled>());
        expect(durable.existsSync(), isFalse);
      },
    );

    test(
      'a folder without a ledger is not set up and no ledger is made',
      () async {
        durable.createSync(recursive: true);

        expect(await resolve(), isA<BackupNotEnrolled>());
        expect(ledgerFile().existsSync(), isFalse);
      },
    );

    test('a ledger that holds no device is not set up', () async {
      await enrol([]);

      expect(await resolve(), isA<BackupNotEnrolled>());
    });
  });

  group('one enrollment', () {
    test("is this installation's device, with its own ledger", () async {
      await enrol(['dev-1']);

      final found = await resolve();

      expect(found, isA<BackupEnrolled>());
      final enrolled = found as BackupEnrolled;
      addTearDown(enrolled.ledger.close);
      expect(enrolled.deviceId, 'dev-1');
      expect(enrolled.deviceName, 'Phone dev-1');
      expect(enrolled.ledger.scope, _scope);
      expect(await enrolled.ledger.devices(), hasLength(1));
    });

    test('resolving writes nothing: no device, no row, no change', () async {
      await enrol(['dev-1']);
      final before = ledgerFile().readAsBytesSync();

      final found = await resolve() as BackupEnrolled;
      await found.ledger.close();

      expect(ledgerFile().readAsBytesSync(), before);
    });
  });

  group('no guessing', () {
    test('several devices are not resolved to one', () async {
      await enrol(['dev-1', 'dev-2']);

      final found = await resolve();

      expect(found, isA<BackupEnrollmentUnresolved>());
      expect(
        (found as BackupEnrollmentUnresolved).reason,
        BackupEnrollmentProblem.severalDevices,
      );
    });

    test(
      "another account's ledger at the path is refused and left alone",
      () async {
        await enrol(['dev-1'], scope: _other);
        final before = ledgerFile().readAsBytesSync();

        final found = await resolve();

        expect(
          (found as BackupEnrollmentUnresolved).reason,
          BackupEnrollmentProblem.otherAccount,
        );
        expect(ledgerFile().readAsBytesSync(), before);
      },
    );

    test(
      'a file that is not a ledger is unreadable, not "not set up"',
      () async {
        durable.createSync(recursive: true);
        ledgerFile().writeAsStringSync('this is not a database');

        final found = await resolve();

        expect(
          (found as BackupEnrollmentUnresolved).reason,
          BackupEnrollmentProblem.unreadable,
        );
        expect(ledgerFile().readAsStringSync(), 'this is not a database');
      },
    );

    test(
      'a ledger that exists but cannot be opened by this build says so',
      () async {
        await enrol(['dev-1']);

        final found = await resolve(withOpener: false);

        expect(
          (found as BackupEnrollmentUnresolved).reason,
          BackupEnrollmentProblem.unavailable,
        );
      },
    );

    test('an opener that throws is unreadable', () async {
      await enrol(['dev-1']);

      final found = await resolveBackupEnrollment(
        durable: durable,
        scope: _scope,
        openLedger: (_, _) => throw StateError('no sqlite'),
      );

      expect(
        (found as BackupEnrollmentUnresolved).reason,
        BackupEnrollmentProblem.unreadable,
      );
    });
  });

  group('the account scope', () {
    test('is the canonical origin and the account id', () {
      final scope = backupScopeFor(
        Uri.parse('https://Home.Example:443/'),
        'stube:identity:account:ada',
      );

      expect(scope.server, 'https://home.example');
      expect(scope.account, 'stube:identity:account:ada');
    });

    test('differs by server and by account', () {
      final a = backupScopeFor(Uri.parse('https://a.example'), 'x');

      expect(a, backupScopeFor(Uri.parse('https://a.example/'), 'x'));
      expect(a, isNot(backupScopeFor(Uri.parse('https://b.example'), 'x')));
      expect(a, isNot(backupScopeFor(Uri.parse('https://a.example'), 'y')));
    });
  });
}
