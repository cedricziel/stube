// A share goes on after Photos was closed (photos-share-import 7.4): the headless engine takes up
// what an earlier run of the app left confirmed, for the account it was made for, over the real
// queue, staging and engine against a fake server. No device and no network.

import 'dart:async';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/background_backup.dart' show HeadlessBackupParts;
import 'package:photos/backup/backup_enrollment.dart' show backupScopeFor;
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:photos/import/import_session.dart';
import 'package:photos/import/share_eligibility.dart'
    show EligibleAccount, Staged;
import 'package:photos/import/share_intake.dart';
import 'package:photos/import/share_notice.dart';
import 'package:photos/share_background.dart';
import 'package:stube_core/stube_core.dart';

import 'import/composition_support.dart' show CompositionWire;
import 'import/other_engine_support.dart';
import 'import/share_intake_support.dart' show FakeBridge;
import 'support/app_fixture.dart';

const _household = 'stube:identity:household:h1';
const _wifi = DeviceConditions(network: NetworkState(link: NetworkLink.wifi));
const _mobile = DeviceConditions(
  network: NetworkState(link: NetworkLink.cellular),
);

class _Notices implements ShareNoticePoster {
  final posted = <String>[];

  @override
  Future<bool> post(String account, String share) async {
    posted.add(share);
    return true;
  }

  @override
  Future<void> cancel(String account, String share) async {}

  @override
  Future<void> forget(String account) async {}

  @override
  Future<void> retain(Set<String> accounts) async {}
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  late Phone phone;
  late AccountSession alex;
  late CompositionWire wire;

  Directory durableOf(AccountSession s) =>
      AccountDirectories(phone.accounts)
          .durableFor(s.record.server, s.record.accountId);

  setUp(() async {
    phone = await Phone.create();
    wire = CompositionWire();
    final server = serverAt(
      home,
      modules: {
        'photos': ModuleInfo(
          id: 'photos',
          version: '1',
          apiBase: '/api/photos/v1',
        ),
      },
    );
    await phone.seed(servers: [server], signIn: false);
    final adopted = await phone.sessions().adopt(server, signedIn());
    alex = (adopted as SessionAdopted).session;
  });
  tearDown(() => phone.dispose());

  // An earlier run of the app: a share staged and confirmed, then the app stopped.
  Future<void> confirmedByAnEarlierRun({bool mobileData = false}) async {
    final durable = durableOf(alex);
    final scope = backupScopeFor(alex.record.server, alex.record.accountId);
    ImportSessionStamp stamp() => ImportSessionStamp(
      scope: scope,
      household: _household,
      tokenGeneration: 1,
      aclEpoch: 0,
    );
    final earlier = FakeBridge()
      ..items = 1
      ..declared[0] = 40
      ..active = NativeShare(shareId: 1, itemCount: 1);
    final previous = ImportSession(
      session: alex,
      durable: durable,
      scope: scope,
      stamp: () => stamp(),
      bridge: earlier,
      httpClient: wire,
      conditions: () async => _wifi,
      freeSpace: (_) async => 1 << 40,
      onAuthenticationFailure: (_) async {},
      ledger: AccountSelection(phone.accountsSelectionFile),
      photosModuleOn: (_) => true,
      newBatchId: () => 'b1',
      stopWait: const Duration(milliseconds: 200),
    );
    final comp = (await previous.open())!;
    await previous.queue!.recordLandingFolder(
      owner: scope,
      householdId: _household,
      folderId: wire.folder,
      name: 'Shared to Stube',
      now: DateTime.now().toUtc(),
    );
    final staged = await comp.intake.stage(
      earlier.active!,
      EligibleAccount(scope: scope, household: _household),
      1,
    );
    await comp.intake.confirm((staged as Staged).share);
    if (mobileData) await previous.queue!.allowCellular('b1', allowed: true);
    await previous.end();
    await earlier.dispose();
  }

  Future<bool> run({
    DeviceConditions conditions = _wifi,
    ShareNoticePoster notices = const MethodChannelShareNotices(),
  }) => runBackgroundSharesFor(
    [alex],
    phone.accounts,
    wire,
    Completer<void>().future,
    HeadlessBackupParts(
      conditions: () async => conditions,
      currentHousehold: () async => _household,
    ),
    freeSpace: (_) async => 1 << 40,
    notices: notices,
  );

  Future<List<String>> states() async {
    final durable = durableOf(alex);
    final scope = backupScopeFor(alex.record.server, alex.record.accountId);
    final queue = await ImportQueue.open(
      openImportWriterDatabase(importQueueFileFor(durable)),
      scope,
    );
    final found = [for (final i in await queue.items('b1')) i.state];
    await queue.close();
    return found;
  }

  test('background_run_takes_up_an_unfinished_share', () async {
    await confirmedByAnEarlierRun();

    expect(await run(), isTrue);

    expect(wire.where('POST', '/api/files/v1/files'), hasLength(1));
    expect(await states(), ['done']);
    // A second start finds nothing left and sends nothing again.
    final sent = wire.log.length;
    expect(await run(), isTrue);
    expect(wire.log, hasLength(sent));
  });

  test('a run without the app tells a share a week old, and sends nothing', () async {
    await confirmedByAnEarlierRun();
    final scope = backupScopeFor(alex.record.server, alex.record.accountId);
    final queue = await ImportQueue.open(
      openImportWriterDatabase(importQueueFileFor(durableOf(alex))),
      scope,
    );
    await queue.database.customStatement(
      'UPDATE import_batch SET confirmed_at = confirmed_at - ${const Duration(days: 8).inMilliseconds}',
    );
    await queue.close();
    final notices = _Notices();

    expect(await run(notices: notices), isTrue);
    expect(await run(notices: notices), isTrue);

    expect(notices.posted, ['b1']);
    expect(wire.where('POST', '/api/files/v1/files'), isEmpty);
    expect(await states(), ['held']);
  });

  test('a week-old share is told while the server does not answer', () async {
    await confirmedByAnEarlierRun();
    final queue = await ImportQueue.open(
      openImportWriterDatabase(importQueueFileFor(durableOf(alex))),
      backupScopeFor(alex.record.server, alex.record.accountId),
    );
    await queue.database.customStatement(
      'UPDATE import_batch SET confirmed_at = confirmed_at - ${const Duration(days: 8).inMilliseconds}',
    );
    await queue.close();
    final notices = _Notices();

    final done = await runBackgroundSharesFor(
      [alex],
      phone.accounts,
      wire,
      Completer<void>().future,
      HeadlessBackupParts(
        conditions: () async => _wifi,
        currentHousehold: () async => null,
      ),
      freeSpace: (_) async => 1 << 40,
      notices: notices,
    );

    expect(done, isFalse);
    expect(notices.posted, ['b1']);
  });

  test('a_share_without_mobile_data_waits_for_wifi', () async {
    await confirmedByAnEarlierRun();

    expect(await run(conditions: _mobile), isFalse);
    expect(wire.where('POST', '/api/files/v1/files'), isEmpty);

    expect(await run(), isTrue);
    expect(await states(), ['done']);
  });

  test('a share that allows mobile data goes over it', () async {
    await confirmedByAnEarlierRun(mobileData: true);

    expect(await run(conditions: _mobile), isTrue);
    expect(await states(), ['done']);
  });

  test('a task taken back at once is not done and keeps the share', () async {
    await confirmedByAnEarlierRun();

    final done = await runBackgroundSharesFor(
      [alex],
      phone.accounts,
      wire,
      Future<void>.value(),
      HeadlessBackupParts(
        conditions: () async => _wifi,
        currentHousehold: () async => _household,
      ),
      freeSpace: (_) async => 1 << 40,
    );

    expect(done, isFalse);
    expect(await run(), isTrue);
    expect(await states(), ['done']);
  });

  test(
    'a household read that never answers does not outlast a yield',
    () async {
      await confirmedByAnEarlierRun();
      final yielded = Completer<void>();
      final asked = Completer<void>();

      final done = runBackgroundSharesFor(
        [alex],
        phone.accounts,
        wire,
        yielded.future,
        HeadlessBackupParts(
          conditions: () async => _wifi,
          currentHousehold: () {
            asked.complete();
            return Completer<String?>().future;
          },
        ),
        freeSpace: (_) async => 1 << 40,
      );
      await asked.future;
      yielded.complete();

      expect(await done.timeout(const Duration(seconds: 2)), isFalse);
    },
  );

  test('a queue that cannot be opened now is tried again', () async {
    await confirmedByAnEarlierRun();
    final file = importQueueFileFor(durableOf(alex));
    final kept = await file.readAsBytes();
    await file.writeAsString('not a database, for now');

    expect(await run(), isFalse);

    await file.writeAsBytes(kept);
    expect(await run(), isTrue);
    expect(await states(), ['done']);
  });

  test('nothing is sent while the opened app has the share', () async {
    await confirmedByAnEarlierRun();
    // The app's engine, as another isolate of this process.
    final app = await OtherEngine.start();
    addTearDown(app.kill);
    expect(await app.call('acquire', durableOf(alex)), 'acquired');
    final sent = wire.log.length;

    expect(await run(), isFalse);
    expect(wire.log, hasLength(sent));

    await app.call('release', durableOf(alex));
    expect(await run(), isTrue);
    expect(await states(), ['done']);
  });

  test('a_sign_out_stops_the_share_of_that_account', () async {
    await confirmedByAnEarlierRun();
    final release = wire.upload.hold((s) => s.method == 'PATCH');
    addTearDown(release);
    final running = run();
    while (!(wire.upload.held?.isCompleted ?? false)) {
      await Future<void>.delayed(const Duration(milliseconds: 20));
    }

    final selection = AccountSelection(phone.accountsSelectionFile);
    await selection.load();
    await selection.beginSignOut(
      alex.record.accountKey,
      alex.record.server.toString(),
    );
    await running.timeout(const Duration(seconds: 20));
    release();

    expect(wire.where('POST', '/api/files/v1/files'), isEmpty);
  });

  test('an account with no share is left alone', () async {
    final before = phone.files().keys.toSet();

    expect(await run(), isTrue);

    expect(wire.log, isEmpty);
    expect(phone.files().keys.toSet(), before);
  });
}
