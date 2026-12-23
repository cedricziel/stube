// "Continue backup of <device>", the registration half (mobile-apps 17.2): the person chose a
// folder this discovery offered, by its id, and the app registers a device that is bound to
// exactly that folder. The setup stays pending (a Continue is finished only once its ledger is
// reconciled, which is not wired yet), nothing is created or renamed in Files whatever happens,
// and no run starts from it. Real session, real ledger in a real file, real Files clients over
// the Files fake.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:drift/drift.dart'
    show ApplyInterceptor, QueryExecutor, QueryInterceptor, driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/backup/backup_access.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/backup_run_start.dart';
import 'package:photos/backup/existing_device_folders.dart';
import 'package:photos/backup/foreground_backup.dart';
import 'package:photos/backup/ledger_file.dart';
import 'package:photos/backup/library_source.dart';
import 'package:stube_core/stube_core.dart';

import '../support/app_fixture.dart' show FakeSecrets;
import 'support/fake_files_server.dart';

final _origin = Uri.parse('https://home.example.test');
const _account = 'stube:identity:account:alex';
const _household = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008';
const _other = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60009';
const _anna = "Anna's iPhone";
final _t0 = DateTime.utc(2026, 3, 1, 12);

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Directory dir;
  late Directory locks;
  late AccountDirectories directories;
  late Directory durable;
  late AccountScope scope;
  late AccountSession session;
  late FakeFilesServer files;
  late List<http.BaseRequest> requests;
  late http.Client network;
  var current = true;
  String? household = _household;
  var ids = 0;
  var tokens = 0;

  Future<AccountSession> sessionFor() async {
    final tokens = TokenManager.forAccount(
      secrets: FakeSecrets(),
      accountId: _account,
      server: _origin,
      tokenEndpoint: Uri.parse('https://home.example.test/token'),
      clientId: 'stube-app-photos',
      lockDirectory: locks,
      httpClient: MockClient((_) async => http.Response('{}', 500)),
    );
    await tokens.adopt(
      TokenSet(
        accessToken: 'active-token',
        refreshToken: 'refresh-token',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      const SignedInAccount(subject: _account, sessionId: 'session-1'),
      server: _origin,
    );
    return AccountSession(
      record: AccountRecord(
        server: _origin,
        accountId: _account,
        household: _household,
      ),
      server: Server(
        origin: _origin,
        info: ServerInfo(name: 'Home', version: '1', modules: const {}),
      ),
      tokens: tokens,
    );
  }

  BackupRegistrar registrar({
    Future<String?> Function()? currentHousehold,
    CreateBackupLedger? createLedger,
    String Function()? temporaryToken,
  }) => BackupRegistrar(
    session: session,
    directories: directories,
    isCurrent: () => current,
    onAuthenticationFailure: (_) async {},
    httpClient: network,
    currentHousehold: currentHousehold ?? () async => household,
    newDeviceId: () => 'dev-${++ids}',
    clock: () => _t0,
    createLedger: createLedger ?? createBackupLedger,
    temporaryToken:
        temporaryToken ?? () => (++tokens).toRadixString(16).padLeft(16, '0'),
  );

  FakeNode photos() =>
      files.folderAt('Photos') ??
      files.addFolder('Photos', parent: files.root.id);
  FakeNode device(String name) => files.addFolder(name, parent: photos().id);
  ExistingDeviceFolder chosen(FakeNode folder) =>
      ExistingDeviceFolder(id: folder.id, name: folder.name);

  BackupContinueRequest continuing(
    ExistingDeviceFolder folder, {
    BackupPolicy policy = const BackupPolicy(),
    DateTime? since,
    AccountScope? onScope,
  }) => BackupContinueRequest(
    scope: onScope ?? scope,
    folder: folder,
    policy: policy,
    since: since,
    access: const BackupAccess(media: LibraryAccess.full, location: true),
  );

  BackupRegistrationRequest fresh({String name = 'Pixel 8'}) =>
      BackupRegistrationRequest(
        scope: scope,
        deviceName: name,
        policy: const BackupPolicy(),
        since: null,
      );

  Future<BackupRegistrationFailure> failureOf(
    Future<Object?> Function() action,
  ) async {
    try {
      await action();
    } on BackupRegistrationFailure catch (e) {
      return e;
    }
    fail('expected the registration to fail');
  }

  Future<List<DeviceRow>> devicesOnDisk() async {
    final ledger = await openExistingBackupLedger(
      File('${durable.path}/$backupLedgerFileName'),
      scope,
    );
    addTearDown(ledger.close);
    return ledger.devices();
  }

  File recordFile() => File('${durable.path}/$backupSetupFileName');
  Map<String, Object?> recordJson() =>
      jsonDecode(recordFile().readAsStringSync()) as Map<String, Object?>;
  bool ledgerExists() =>
      File('${durable.path}/$backupLedgerFileName').existsSync();

  /// Nothing was written to Files, whatever the registration did.
  void expectFilesUntouched({String? reason}) {
    expect(
      files.seen.where((r) => r.method != 'GET'),
      isEmpty,
      reason: reason ?? 'a Continue only reads: nothing is created or renamed',
    );
  }

  bool listsChildren(FilesSeen r, FakeNode of) =>
      r.path == '/api/files/v1/folders/${of.uuid}/children';

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('cont');
    locks = Directory('${dir.path}/locks')..createSync();
    directories = AccountDirectories(Directory('${dir.path}/app'));
    durable = directories.durableFor(_origin, _account);
    scope = backupScopeFor(_origin, _account);
    session = await sessionFor();
    files = FakeFilesServer();
    requests = [];
    network = MockClient.streaming((request, body) async {
      requests.add(request);
      return files.client.send(
        http.Request(request.method, request.url)
          ..headers.addAll(request.headers)
          ..bodyBytes = await body.toBytes(),
      );
    });
    current = true;
    household = _household;
    ids = 0;
    tokens = 0;
  });
  tearDown(() => dir.delete(recursive: true));

  group('a chosen folder', () {
    test('is_the_root_folder_of_a_new_device_named_after_it', () async {
      final folder = device(_anna);

      final prepared = await registrar().prepareContinue(
        continuing(chosen(folder)),
      );

      expect(prepared.deviceId, 'dev-1');
      expect(prepared.deviceName, _anna);
      expect(prepared.household, _household);
      expect(prepared.resumed, isFalse);
      expect(prepared.folder.id, folder.id);
      final row = (await devicesOnDisk()).single;
      expect(row.id, 'dev-1');
      expect(row.name, _anna);
      expect(row.household, _household);
      expect(row.rootFolderId, folder.id);
    });

    test('makes_and_renames_nothing_in_files', () async {
      final folder = device(_anna);
      final before = files.nodes.length;

      await registrar().prepareContinue(continuing(chosen(folder)));

      expectFilesUntouched();
      expect(files.nodes.length, before);
      expect(files.folderAt('Photos/$_anna')!.id, folder.id);
    });

    test('reads_no_file_of_it_that_is_reconciliation', () async {
      final folder = device(_anna);
      files.addFile('IMG_1.jpg', '1' * 64, parent: folder.id);

      await registrar().prepareContinue(continuing(chosen(folder)));

      expect(files.seen.where((r) => listsChildren(r, folder)), isEmpty);
    });

    test('stays_pending_in_a_record_that_old_builds_cannot_read', () async {
      final folder = device(_anna);
      final since = DateTime(2026, 2, 17);
      const policy = BackupPolicy(
        cellular: CellularUse.photos,
        pauseOnBatterySaver: false,
        onlyWhileCharging: true,
        includeVideos: false,
      );

      await registrar().prepareContinue(
        continuing(chosen(folder), policy: policy, since: since),
      );

      final raw = recordJson();
      expect(raw['version'], 2);
      expect(raw['state'], 'pending');
      expect(raw['mode'], 'continue');
      expect(raw['continueFolderId'], folder.id);
      expect(raw['deviceName'], _anna);
      final setup = (await readBackupSetup(durable, scope))!;
      expect(setup.state, BackupSetupState.pending);
      expect(setup.continueFolder!.id, folder.id);
      expect(setup.continueFolder!.name, _anna);
      expect(setup.deviceId, 'dev-1');
      expect(setup.household, _household);
      expect(setup.policy.cellular, CellularUse.photos);
      expect(setup.policy.includeVideos, isFalse);
      expect(setup.since!.isAtSameMomentAs(since), isTrue);
    });

    test('a_new_device_still_writes_the_legacy_record', () async {
      await registrar().register(fresh());

      final raw = recordJson();
      expect(raw['version'], 1);
      expect(raw.containsKey('mode'), isFalse);
      expect((await readBackupSetup(durable, scope))!.continueFolder, isNull);
    });

    test('no_run_starts_while_it_is_pending', () async {
      final folder = device(_anna);
      await registrar().prepareContinue(continuing(chosen(folder)));

      final start = BackupRunStart(
        session: session,
        directories: directories,
        source: deviceLibrarySource(),
        conditions: () async => const DeviceConditions(
          network: NetworkState(link: NetworkLink.wifi),
        ),
        isCurrent: () => current,
        sessionEnded: Completer<void>().future,
        onAuthenticationFailure: (_) async {},
        httpClient: network,
        uploadClient: network,
        currentHousehold: () async => household,
      );
      try {
        await start.prepare();
        fail('a pending Continue must not be started');
      } on BackupRunRefused catch (refused) {
        expect(refused.refusal, BackupRunRefusal.setupUnfinished);
      }
    });

    test('is_asked_again_and_continued_when_it_is_asked_twice', () async {
      final folder = device(_anna);
      await registrar().prepareContinue(continuing(chosen(folder)));

      final again = await registrar().prepareContinue(
        continuing(chosen(folder)),
      );

      expect(again.deviceId, 'dev-1');
      expect(again.resumed, isTrue);
      expect(ids, 1, reason: 'one id was ever drawn');
      expect((await devicesOnDisk()).single.rootFolderId, folder.id);
      expect(recordJson()['state'], 'pending');
      expectFilesUntouched();
    });

    test('of_another_account_is_refused_before_anything_is_read', () async {
      final folder = device(_anna);

      final failure = await failureOf(
        () => registrar().prepareContinue(
          continuing(
            chosen(folder),
            onScope: backupScopeFor(_origin, 'stube:identity:account:other'),
          ),
        ),
      );

      expect(failure.problem, BackupRegistrationProblem.otherAccount);
      expect(files.seen, isEmpty);
      expect(ledgerExists(), isFalse);
    });
  });

  group('a folder that does not hold up', () {
    Future<void> expectRefused(
      ExistingDeviceFolder folder,
      BackupRegistrationProblem problem, {
      String? reason,
    }) async {
      final failure = await failureOf(
        () => registrar().prepareContinue(continuing(folder)),
      );

      expect(failure.problem, problem);
      expect(failure.reason, reason);
      expect(ledgerExists(), isFalse, reason: 'nothing was bound');
      expect(recordJson, throwsA(anything), reason: 'no setup was started');
      expectFilesUntouched(reason: 'never falls back to creating it');
    }

    test('deleted_since_it_was_offered', () async {
      final folder = device(_anna);
      files.delete(folder);

      await expectRefused(
        chosen(folder),
        BackupRegistrationProblem.continueFolderChanged,
      );
    });

    test('renamed_since_it_was_offered', () async {
      final folder = device(_anna);
      final offered = chosen(folder);
      folder.name = 'Renamed';

      await expectRefused(
        offered,
        BackupRegistrationProblem.continueFolderChanged,
      );
    });

    test('moved_out_of_photos_since_it_was_offered', () async {
      final folder = device(_anna);
      final offered = chosen(folder);
      folder.parent = files.addFolder('Elsewhere', parent: files.root.id).id;

      await expectRefused(
        offered,
        BackupRegistrationProblem.continueFolderChanged,
      );
    });

    test('replaced_by_another_folder_of_the_same_name_is_not_it', () async {
      final folder = device(_anna);
      final offered = chosen(folder);
      files.delete(folder);
      device(_anna);

      await expectRefused(
        offered,
        BackupRegistrationProblem.continueFolderChanged,
      );
    });

    test('a_name_alone_selects_nothing', () async {
      device(_anna);

      await expectRefused(
        const ExistingDeviceFolder(
          id: 'stube:files:folder:00000000-0000-4000-8000-999999999999',
          name: _anna,
        ),
        BackupRegistrationProblem.continueFolderChanged,
      );
    });

    test('whose_name_cannot_be_a_device_name', () async {
      final folder = device('a/b');

      await expectRefused(
        chosen(folder),
        BackupRegistrationProblem.continueFolderChanged,
      );
    });

    test('shared_since_it_was_offered', () async {
      final folder = device(_anna);
      files.grants.add(folder.id);

      await expectRefused(
        chosen(folder),
        BackupRegistrationProblem.folderBlocked,
        reason: 'backup-folder-shared',
      );
    });

    test('made_public_since_it_was_offered', () async {
      final folder = device(_anna);
      files.publicLinks.add(folder.id);

      await expectRefused(
        chosen(folder),
        BackupRegistrationProblem.folderBlocked,
        reason: 'backup-folder-shared',
      );
    });

    test('under_a_shared_photos_folder', () async {
      final folder = device(_anna);
      files.grants.add(photos().id);

      await expectRefused(
        chosen(folder),
        BackupRegistrationProblem.folderBlocked,
        reason: 'backup-folder-shared',
      );
    });

    test('whose_path_cannot_be_read', () async {
      final folder = device(_anna);
      files.intercept = (r) =>
          r.path == '/api/files/v1/nodes/${folder.uuid}/path'
          ? files.refuse(403, 'urn:stube:problem:forbidden')
          : null;

      await expectRefused(
        chosen(folder),
        BackupRegistrationProblem.folderBlocked,
        reason: 'backup-folder-unverified',
      );
    });

    test('while_files_cannot_be_reached_is_a_later_retry', () async {
      final folder = device(_anna);
      files.intercept = (r) => listsChildren(r, photos())
          ? files.refuse(503, 'urn:stube:problem:unavailable')
          : null;

      await expectRefused(
        chosen(folder),
        BackupRegistrationProblem.folderLater,
      );
    });
  });

  group('a session that ends or a household that changes', () {
    test('before_anything_starts', () async {
      final folder = device(_anna);
      current = false;

      final failure = await failureOf(
        () => registrar().prepareContinue(continuing(chosen(folder))),
      );

      expect(failure.problem, BackupRegistrationProblem.sessionEnded);
      expect(files.seen, isEmpty);
      expect(ledgerExists(), isFalse);
    });

    test('while_the_folder_is_checked_outranks_what_files_said', () async {
      final folder = device(_anna);
      files.before = (r) async {
        if (listsChildren(r, photos())) current = false;
      };
      files.intercept = (r) => listsChildren(r, photos())
          ? files.refuse(503, 'urn:stube:problem:unavailable')
          : null;

      final failure = await failureOf(
        () => registrar().prepareContinue(continuing(chosen(folder))),
      );

      expect(failure.problem, BackupRegistrationProblem.sessionEnded);
      expect(ledgerExists(), isFalse);
      expectFilesUntouched();
    });

    test('just_before_the_bind_binds_nothing_and_resumes', () async {
      final folder = device(_anna);
      var asked = 0;
      final failure = await failureOf(
        () => registrar(
          currentHousehold: () async {
            if (++asked == 2) current = false;
            return household;
          },
        ).prepareContinue(continuing(chosen(folder))),
      );

      expect(failure.problem, BackupRegistrationProblem.sessionEnded);
      expect(asked, 2, reason: 'the household is read again at the bind');
      expect(await devicesOnDisk(), isEmpty);
      expect(recordJson()['state'], 'pending');

      current = true;
      final done = await registrar().prepareContinue(
        continuing(chosen(folder)),
      );
      expect(done.deviceId, 'dev-1');
      expect(done.resumed, isTrue);
      expect((await devicesOnDisk()).single.rootFolderId, folder.id);
    });

    test('a_household_that_changed_before_the_bind_binds_nothing', () async {
      final folder = device(_anna);
      var asked = 0;

      final failure = await failureOf(
        () => registrar(
          currentHousehold: () async => ++asked == 1 ? _household : _other,
        ).prepareContinue(continuing(chosen(folder))),
      );

      expect(failure.problem, BackupRegistrationProblem.householdChanged);
      expect(await devicesOnDisk(), isEmpty);
      expectFilesUntouched();
    });

    test('a_household_that_changed_while_pending_is_refused', () async {
      final folder = device(_anna);
      await registrar().prepareContinue(continuing(chosen(folder)));
      household = _other;

      final failure = await failureOf(
        () => registrar().prepareContinue(continuing(chosen(folder))),
      );

      expect(failure.problem, BackupRegistrationProblem.householdChanged);
      expect((await devicesOnDisk()).single.household, _household);
    });
  });

  group('a folder that changes while the household is read for the bind', () {
    // The second read of the household is the last await before the bind: it is held, the
    // folder is changed behind it, and only then is it released.
    late Completer<void> reached;
    late Completer<void> release;

    Future<BackupRegistrationFailure> heldWhile(
      void Function() change,
      ExistingDeviceFolder folder,
    ) async {
      reached = Completer<void>();
      release = Completer<void>();
      var asked = 0;
      final attempt = failureOf(
        () => registrar(
          currentHousehold: () async {
            if (++asked == 2) {
              reached.complete();
              await release.future;
            }
            return household;
          },
        ).prepareContinue(continuing(folder)),
      );
      await reached.future;
      change();
      release.complete();
      return attempt;
    }

    void expectNothingBoundOrMade() {
      expectFilesUntouched(reason: 'never created, never renamed');
    }

    final changes =
        <(String, void Function(FakeNode), BackupRegistrationProblem)>[
          (
            'renamed',
            (f) => f.name = 'Renamed',
            BackupRegistrationProblem.continueFolderChanged,
          ),
          (
            'moved_out_of_photos',
            (f) => f.parent = files
                .addFolder('Elsewhere', parent: files.root.id)
                .id,
            BackupRegistrationProblem.continueFolderChanged,
          ),
          (
            'deleted',
            (f) => files.delete(f),
            BackupRegistrationProblem.continueFolderChanged,
          ),
          (
            'shared',
            (f) => files.grants.add(f.id),
            BackupRegistrationProblem.folderBlocked,
          ),
          (
            'made_public',
            (f) => files.publicLinks.add(f.id),
            BackupRegistrationProblem.folderBlocked,
          ),
          (
            'photos_shared',
            (f) => files.grants.add(photos().id),
            BackupRegistrationProblem.folderBlocked,
          ),
        ];

    for (final (label, change, problem) in changes) {
      test('${label}_binds_nothing_and_a_retry_is_safe', () async {
        final folder = device(_anna);
        final offered = chosen(folder);

        final failure = await heldWhile(() => change(folder), offered);

        expect(failure.problem, problem);
        expect(await devicesOnDisk(), isEmpty, reason: 'no row was bound');
        expect(recordJson()['state'], 'pending');
        expectNothingBoundOrMade();
      });

      test('${label}_while_resuming_returns_no_success', () async {
        final folder = device(_anna);
        final offered = chosen(folder);
        await registrar().prepareContinue(continuing(offered));

        final failure = await heldWhile(() => change(folder), offered);

        expect(failure.problem, problem);
        expect((await devicesOnDisk()).single.rootFolderId, folder.id);
        expect(recordJson()['state'], 'pending');
        expectNothingBoundOrMade();
      });
    }

    test('a_replaced_folder_of_the_same_name_binds_nothing', () async {
      final folder = device(_anna);
      final offered = chosen(folder);

      final failure = await heldWhile(() {
        files.delete(folder);
        device(_anna);
      }, offered);

      expect(failure.problem, BackupRegistrationProblem.continueFolderChanged);
      expect(await devicesOnDisk(), isEmpty);
      expectNothingBoundOrMade();
    });

    test('an_unchanged_folder_is_bound_after_the_wait', () async {
      final folder = device(_anna);
      reached = Completer<void>();
      release = Completer<void>();
      var asked = 0;
      final attempt = registrar(
        currentHousehold: () async {
          if (++asked == 2) {
            reached.complete();
            await release.future;
          }
          return household;
        },
      ).prepareContinue(continuing(chosen(folder)));
      await reached.future;
      release.complete();

      expect((await attempt).folder.id, folder.id);
      expect((await devicesOnDisk()).single.rootFolderId, folder.id);
    });

    test('a_pending_retry_binds_once_the_folder_holds_again', () async {
      final folder = device(_anna);
      final offered = chosen(folder);
      await heldWhile(() => files.grants.add(folder.id), offered);
      files.grants.remove(folder.id);

      final done = await registrar().prepareContinue(continuing(offered));

      expect(done.resumed, isTrue);
      expect(done.deviceId, 'dev-1');
      expect((await devicesOnDisk()).single.rootFolderId, folder.id);
      expectNothingBoundOrMade();
    });

    test('a_session_that_ends_during_the_last_check_binds_nothing', () async {
      final folder = device(_anna);
      var lastCheck = false;
      files.before = (r) async {
        if (lastCheck && listsChildren(r, photos())) current = false;
      };
      var asked = 0;

      final failure = await failureOf(
        () => registrar(
          currentHousehold: () async {
            if (++asked == 2) lastCheck = true;
            return household;
          },
        ).prepareContinue(continuing(chosen(folder))),
      );

      expect(failure.problem, BackupRegistrationProblem.sessionEnded);
      expect(await devicesOnDisk(), isEmpty);
      expectNothingBoundOrMade();
    });
  });

  group('a session that ends after the device was written', () {
    CreateBackupLedger through(_Gate gate) =>
        (file, scope) =>
            BackupLedger.open(NativeDatabase(file).interceptWith(gate), scope);

    Future<void> expectCommittedAndRetryable(
      FakeNode folder,
      BackupRegistrationFailure failure,
    ) async {
      expect(failure.problem, BackupRegistrationProblem.sessionEnded);
      expect((await devicesOnDisk()).single.rootFolderId, folder.id);
      expect(recordJson()['state'], 'pending');
      expectFilesUntouched();

      current = true;
      final again = await registrar().prepareContinue(
        continuing(chosen(folder)),
      );

      expect(again.deviceId, 'dev-1');
      expect(again.resumed, isTrue);
      expect(ids, 1, reason: 'one id was ever drawn');
      expect((await devicesOnDisk()).length, 1, reason: 'no second device');
    }

    test('during_the_write_is_no_success_and_a_retry_resumes', () async {
      final folder = device(_anna);
      final gate = _Gate()
        ..afterInsert = (sql) {
          if (sql.contains('"device"')) current = false;
        };

      final failure = await failureOf(
        () =>
            registrar(createLedger: through(gate))
                .prepareContinue(continuing(chosen(folder))),
      );

      await expectCommittedAndRetryable(folder, failure);
    });

    test(
      'while_the_ledger_is_closed_is_no_success_and_a_retry_resumes',
      () async {
        final folder = device(_anna);
        final gate = _Gate();
        gate.afterClose = () => current = false;

        final failure = await failureOf(
          () =>
              registrar(createLedger: through(gate))
                  .prepareContinue(continuing(chosen(folder))),
        );

        await expectCommittedAndRetryable(folder, failure);
      },
    );

    test('a_new_device_is_no_success_either', () async {
      final gate = _Gate();
      gate.afterClose = () => current = false;

      final failure = await failureOf(
        () => registrar(createLedger: through(gate)).register(fresh()),
      );

      expect(failure.problem, BackupRegistrationProblem.sessionEnded);
    });
  });

  group('a parent that is renamed while the path is read', () {
    bool readsPath(FilesSeen r, FakeNode of) =>
        r.path == '/api/files/v1/nodes/${of.uuid}/path';

    test('the_final_confirmation_binds_nothing', () async {
      final folder = device(_anna);
      var paths = 0;
      files.before = (r) async {
        if (readsPath(r, folder) && ++paths == 2) {
          photos().name = 'Elsewhere';
        }
      };

      final failure = await failureOf(
        () => registrar().prepareContinue(continuing(chosen(folder))),
      );

      expect(failure.problem, BackupRegistrationProblem.continueFolderChanged);
      expect(await devicesOnDisk(), isEmpty);
      expect(recordJson()['state'], 'pending');
      expectFilesUntouched();
    });

    test('a_case_only_change_still_holds_up', () async {
      final folder = device(_anna);
      var paths = 0;
      files.before = (r) async {
        if (readsPath(r, folder) && ++paths == 2) photos().name = 'PHOTOS';
      };

      final done = await registrar().prepareContinue(
        continuing(chosen(folder)),
      );

      expect(done.folder.id, folder.id);
      expect((await devicesOnDisk()).single.rootFolderId, folder.id);
    });
  });

  group('whether the setup was kept when the folder fails', () {
    test('a first look that fails keeps nothing', () async {
      final folder = device(_anna);
      files.delete(folder);

      final failure = await failureOf(
        () => registrar().prepareContinue(continuing(chosen(folder))),
      );

      expect(failure.setupKept, isFalse);
      expect(recordFile().existsSync(), isFalse);
    });

    test(
      'a last look that fails after the record was written says so',
      () async {
        final folder = device(_anna);
        var asked = 0;
        final failure = await failureOf(
          () => registrar(
            currentHousehold: () async {
              if (++asked == 2) files.grants.add(folder.id);
              return household;
            },
          ).prepareContinue(continuing(chosen(folder))),
        );

        expect(failure.problem, BackupRegistrationProblem.folderBlocked);
        expect(failure.setupKept, isTrue);
        expect(recordJson()['state'], 'pending');
      },
    );

    test('a look that fails on a resume says so', () async {
      final folder = device(_anna);
      await registrar().prepareContinue(continuing(chosen(folder)));
      files.delete(folder);

      final failure = await failureOf(
        () => registrar().prepareContinue(continuing(chosen(folder))),
      );

      expect(failure.problem, BackupRegistrationProblem.continueFolderChanged);
      expect(failure.setupKept, isTrue);
    });

    test(
      'a failure that is not about the folder carries no such claim',
      () async {
        final folder = device(_anna);
        current = false;

        final failure = await failureOf(
          () => registrar().prepareContinue(continuing(chosen(folder))),
        );

        expect(failure.setupKept, isFalse);
      },
    );
  });

  group('an interrupted Continue', () {
    test(
      'a_ledger_that_fails_to_write_the_device_leaves_a_pending_setup',
      () async {
        final folder = device(_anna);
        final gate = _Gate()..failInsert = (sql) => sql.contains('"device"');

        final failure = await failureOf(
          () => registrar(
            createLedger: (file, scope) => BackupLedger.open(
              NativeDatabase(file).interceptWith(gate),
              scope,
            ),
          ).prepareContinue(continuing(chosen(folder))),
        );

        expect(failure.problem, BackupRegistrationProblem.ledgerUnreadable);
        expect(await devicesOnDisk(), isEmpty, reason: 'no half device');
        final pending = (await readBackupSetup(durable, scope))!;
        expect(pending.state, BackupSetupState.pending);
        expect(pending.continueFolder!.id, folder.id);

        final done = await registrar().prepareContinue(
          continuing(chosen(folder)),
        );

        expect(done.deviceId, pending.deviceId);
        expect(done.resumed, isTrue);
        expect(ids, 1, reason: 'one id was ever drawn');
        expect((await devicesOnDisk()).single.rootFolderId, folder.id);
        expectFilesUntouched();
      },
    );

    test('a_record_that_cannot_be_written_binds_nothing', () async {
      final folder = device(_anna);

      final failure = await failureOf(
        () =>
            registrar(temporaryToken: () => 'not-a-token')
                .prepareContinue(continuing(chosen(folder))),
      );

      expect(failure.problem, BackupRegistrationProblem.storage);
      expect(recordFile().existsSync(), isFalse);
      expect(ledgerExists() ? await devicesOnDisk() : <DeviceRow>[], isEmpty);
      expectFilesUntouched();
    });

    test('a_folder_gone_on_the_retry_is_never_made_again', () async {
      final folder = device(_anna);
      await registrar().prepareContinue(continuing(chosen(folder)));
      files.delete(folder);

      final failure = await failureOf(
        () => registrar().prepareContinue(continuing(chosen(folder))),
      );

      expect(failure.problem, BackupRegistrationProblem.continueFolderChanged);
      expectFilesUntouched(reason: 'not created, not found by name');
      expect(files.folderAt('Photos/$_anna'), isNull);
      expect((await devicesOnDisk()).single.rootFolderId, folder.id);
      expect(recordJson()['state'], 'pending');
    });

    test('a_folder_shared_on_the_retry_is_refused', () async {
      final folder = device(_anna);
      await registrar().prepareContinue(continuing(chosen(folder)));
      files.grants.add(folder.id);

      final failure = await failureOf(
        () => registrar().prepareContinue(continuing(chosen(folder))),
      );

      expect(failure.problem, BackupRegistrationProblem.folderBlocked);
      expect(failure.reason, 'backup-folder-shared');
    });
  });

  group('the other way is never taken on a retry', () {
    test('a_new_device_cannot_take_over_a_pending_continue', () async {
      final folder = device(_anna);
      await registrar().prepareContinue(continuing(chosen(folder)));
      final record = recordFile().readAsStringSync();
      final writes = files.seen.length;

      final failure = await failureOf(() => registrar().register(fresh()));

      expect(failure.problem, BackupRegistrationProblem.setupModeChanged);
      expect(recordFile().readAsStringSync(), record);
      expect(files.seen.length, writes, reason: 'nothing was sent to Files');
      final row = (await devicesOnDisk()).single;
      expect((row.name, row.rootFolderId), (_anna, folder.id));
    });

    test('a_new_device_that_was_started_cannot_become_a_continue', () async {
      final folder = device(_anna);
      // A new setup that stopped: its folder name is taken, so it is pending with a device.
      device('Pixel 8');
      final stopped = await failureOf(() => registrar().register(fresh()));
      expect(stopped.problem, BackupRegistrationProblem.folderNameTaken);
      final record = recordFile().readAsStringSync();
      final before = files.seen.length;

      final failure = await failureOf(
        () => registrar().prepareContinue(continuing(chosen(folder))),
      );

      expect(failure.problem, BackupRegistrationProblem.setupModeChanged);
      expect(recordFile().readAsStringSync(), record);
      expect(files.seen.length, before);
      expect((await devicesOnDisk()).single.rootFolderId, isNull);
    });

    test('another_folder_cannot_replace_the_chosen_one', () async {
      final first = device(_anna);
      final second = device('Pixel 6');
      await registrar().prepareContinue(continuing(chosen(first)));
      final record = recordFile().readAsStringSync();

      final failure = await failureOf(
        () => registrar().prepareContinue(continuing(chosen(second))),
      );

      expect(failure.problem, BackupRegistrationProblem.setupModeChanged);
      expect(recordFile().readAsStringSync(), record);
      expect((await devicesOnDisk()).single.rootFolderId, first.id);
    });

    test('another_folder_cannot_replace_one_that_is_not_bound_yet', () async {
      final first = device(_anna);
      final second = device('Pixel 6');
      final gate = _Gate()..failInsert = (sql) => sql.contains('"device"');
      await failureOf(
        () => registrar(
          createLedger: (file, scope) => BackupLedger.open(
            NativeDatabase(file).interceptWith(gate),
            scope,
          ),
        ).prepareContinue(continuing(chosen(first))),
      );
      final record = recordFile().readAsStringSync();

      final failure = await failureOf(
        () => registrar().prepareContinue(continuing(chosen(second))),
      );

      expect(failure.problem, BackupRegistrationProblem.setupModeChanged);
      expect(recordFile().readAsStringSync(), record);
      expect(await devicesOnDisk(), isEmpty);
    });

    test('a_ledger_bound_elsewhere_is_not_this_continue', () async {
      final first = device(_anna);
      final second = device('Pixel 6');
      await registrar().prepareContinue(continuing(chosen(first)));
      final ledger = await openExistingBackupLedger(
        File('${durable.path}/$backupLedgerFileName'),
        scope,
      );
      await ledger.replaceRootFolder('dev-1', second.id, expectedOld: first.id);
      await ledger.close();

      final failure = await failureOf(
        () => registrar().prepareContinue(continuing(chosen(first))),
      );

      expect(failure.problem, BackupRegistrationProblem.setupModeChanged);
      expect((await devicesOnDisk()).single.rootFolderId, second.id);
    });

    test('a_finished_setup_is_not_continued_over', () async {
      await registrar().register(fresh());
      final folder = device(_anna);

      final failure = await failureOf(
        () => registrar().prepareContinue(continuing(chosen(folder))),
      );

      expect(failure.problem, BackupRegistrationProblem.alreadySetUp);
    });

    test('a_device_with_no_record_is_not_continued_over', () async {
      await registrar().register(fresh());
      recordFile().deleteSync();
      final folder = device(_anna);

      final failure = await failureOf(
        () => registrar().prepareContinue(continuing(chosen(folder))),
      );

      expect(failure.problem, BackupRegistrationProblem.alreadySetUp);
    });
  });

  group('the setup record of a Continue', () {
    Future<void> writeRecord(Map<String, Object?> changes) async {
      final folder = device(_anna);
      await registrar().prepareContinue(continuing(chosen(folder)));
      final raw = recordJson()..addAll(changes);
      raw.removeWhere((_, v) => v == #absent);
      recordFile().writeAsStringSync(jsonEncode(raw));
    }

    Future<void> expectUnreadable(Map<String, Object?> changes) async {
      await writeRecord(changes);
      await expectLater(
        readBackupSetup(durable, scope),
        throwsA(isA<BackupSetupUnreadable>()),
      );
      final failure = await failureOf(
        () => registrar().prepareContinue(
          continuing(chosen(files.folderAt('Photos/$_anna')!)),
        ),
      );
      expect(failure.problem, BackupRegistrationProblem.setupUnreadable);
    }

    test('without_its_target_is_unreadable', () {
      return expectUnreadable({'continueFolderId': #absent});
    });

    test('with_a_target_that_is_not_a_folder_id_is_unreadable', () {
      return expectUnreadable({'continueFolderId': 'stube:files:file:x'});
    });

    test('with_a_name_that_is_not_the_targets_is_unreadable', () {
      return expectUnreadable({'deviceName': 'Pixel 8'});
    });

    test('with_another_mode_is_unreadable', () {
      return expectUnreadable({'mode': 'new'});
    });

    test('with_no_mode_is_unreadable', () {
      return expectUnreadable({'mode': #absent});
    });

    test('with_an_unknown_version_is_unreadable', () {
      return expectUnreadable({'version': 3});
    });

    test('downgraded_to_the_legacy_version_is_unreadable', () {
      return expectUnreadable({'version': 1});
    });
  });
}

final class _Gate extends QueryInterceptor {
  bool Function(String sql)? failInsert;

  /// Runs right after an insert was committed.
  void Function(String sql)? afterInsert;

  /// Runs right after the database was closed.
  void Function()? afterClose;

  @override
  Future<void> close(QueryExecutor inner) async {
    await super.close(inner);
    afterClose?.call();
  }

  @override
  Future<int> runInsert(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) {
    if (failInsert?.call(statement) ?? false) throw StateError('disk write');
    return super.runInsert(executor, statement, args).then((id) {
      afterInsert?.call(statement);
      return id;
    });
  }
}
