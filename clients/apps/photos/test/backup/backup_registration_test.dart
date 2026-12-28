// Registering a device behind the onboarding's submit port (mobile-apps 17.1): the confirmed
// name, policy and start day, one stable device identity, the account's household and a private
// Files folder, kept across an interrupted setup, and never over another device or a folder that
// is already there. Real session, real ledger in a real file in the account's durable folder,
// real FilesTarget; the server is the Files fake.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:drift/drift.dart'
    show QueryExecutor, QueryInterceptor, ApplyInterceptor, driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/backup/backup_access.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/backup_registration_port.dart';
import 'package:photos/backup/backup_run.dart';
import 'package:photos/backup/device_folder_name.dart';
import 'package:photos/backup/foreground_backup.dart';
import 'package:photos/backup/ledger_file.dart';
import 'package:photos/backup/library_source.dart' show LibraryAccess;
import 'package:photos/photos_backup_onboarding.dart';
import 'package:photos/photos_backup_setup_form.dart';
import 'package:stube_core/stube_core.dart';

import '../support/app_fixture.dart' show FakeSecrets;
import 'support/fake_files_server.dart';

final _origin = Uri.parse('https://home.example.test');
const _account = 'stube:identity:account:alex';
const _household = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008';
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

  Future<AccountSession> sessionFor({String? bound = _household}) async {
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
        household: bound,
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
    AccountSession? as,
    bool Function()? isCurrent,
    String Function()? temporaryToken,
  }) => BackupRegistrar(
    session: as ?? session,
    directories: directories,
    isCurrent: isCurrent ?? () => current,
    onAuthenticationFailure: (_) async {},
    httpClient: network,
    currentHousehold: currentHousehold ?? () async => household,
    newDeviceId: () => 'dev-${++ids}',
    clock: () => _t0,
    createLedger: createLedger ?? createBackupLedger,
    temporaryToken:
        temporaryToken ?? () => (++tokens).toRadixString(16).padLeft(16, '0'),
  );

  BackupRegistrationRequest request({
    String name = 'Pixel 8',
    BackupPolicy policy = const BackupPolicy(),
    DateTime? since,
    AccountScope? onScope,
    Set<String>? albums,
    Set<String>? sharedAlbums,
  }) => BackupRegistrationRequest(
    scope: onScope ?? scope,
    deviceName: name,
    policy: policy,
    since: since,
    albums: albums,
    sharedAlbums: sharedAlbums,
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

  bool nothingOnDisk() =>
      !Directory(directories.directoryFor(_origin, _account).path).existsSync();

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('reg');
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

  group('a new device', () {
    test('is_registered_with_its_household_and_a_private_folder', () async {
      final done = await registrar().register(request());

      expect(done.deviceId, 'dev-1');
      expect(done.resumed, isFalse);
      final devices = await devicesOnDisk();
      expect(devices.single.id, 'dev-1');
      expect(devices.single.name, 'Pixel 8');
      expect(devices.single.household, _household);
      expect(devices.single.server, scope.server);
      expect(devices.single.account, _account);
      final folder = files.folderAt('Photos/Pixel 8')!;
      expect(devices.single.rootFolderId, folder.id);
      for (final r in requests) {
        expect(r.url.origin, 'https://home.example.test');
        expect(r.headers['authorization'], 'Bearer active-token');
      }
    });

    test(
      'the_enrollment_reader_finds_exactly_that_device_afterwards',
      () async {
        await registrar().register(request());

        final enrollment = await resolveBackupEnrollment(
          durable: durable,
          scope: scope,
          openLedger: openExistingBackupLedger,
        );

        expect(enrollment, isA<BackupEnrolled>());
        enrollment as BackupEnrolled;
        expect(
          (enrollment.deviceId, enrollment.deviceName),
          ('dev-1', 'Pixel 8'),
        );
        await enrollment.ledger.close();
      },
    );

    test('keeps_the_confirmed_policy_and_start_day', () async {
      final since = DateTime(2026, 2, 17);
      const policy = BackupPolicy(
        cellular: CellularUse.photos,
        pauseOnBatterySaver: false,
        onlyWhileCharging: true,
        includeVideos: false,
      );

      await registrar().register(request(policy: policy, since: since));

      final setup = (await readBackupSetup(durable, scope))!;
      expect(setup.state, BackupSetupState.complete);
      expect(setup.deviceId, 'dev-1');
      expect(setup.deviceName, 'Pixel 8');
      expect(setup.household, _household);
      expect(setup.policy.cellular, CellularUse.photos);
      expect(setup.policy.pauseOnBatterySaver, isFalse);
      expect(setup.policy.onlyWhileCharging, isTrue);
      expect(setup.policy.includeVideos, isFalse);
      expect(setup.since!.isAtSameMomentAs(since), isTrue);
      expect(setup.confirmedAt.isAtSameMomentAs(_t0), isTrue);
    });

    test(
      'all_time_is_kept_as_no_start_day_and_the_default_policy_as_it_is',
      () async {
        await registrar().register(request());

        final setup = (await readBackupSetup(durable, scope))!;
        expect(setup.since, isNull);
        expect(setup.policy.cellular, CellularUse.never);
        expect(setup.policy.pauseOnBatterySaver, isTrue);
        expect(setup.policy.onlyWhileCharging, isFalse);
        expect(setup.policy.includeVideos, isTrue);
      },
    );

    test('leaves_no_temporary_file_and_a_private_account_folder', () async {
      await registrar().register(request());

      expect(
        durable.listSync().map((e) => e.path.split('/').last).toList()..sort(),
        ['backup-setup.json', backupLedgerFileName].toList()..sort(),
      );
    });

    test('the_run_can_start_from_what_registration_left', () async {
      await registrar().register(request(name: 'Pixel 8'));
      final enrolled = await resolveBackupEnrollment(
        durable: durable,
        scope: scope,
        openLedger: openExistingBackupLedger,
      ) as BackupEnrolled;
      addTearDown(enrolled.ledger.close);

      final backup = ForegroundBackup(
        session: session,
        enrolled: enrolled,
        directories: directories,
        source: deviceLibrarySource(),
        conditions: () async => const DeviceConditions(
          network: NetworkState(link: NetworkLink.wifi),
        ),
        policy: () => const BackupPolicy(),
        isCurrent: () => true,
        sessionEnded: Completer<void>().future,
        onAuthenticationFailure: (_) async {},
        httpClient: network,
        uploadClient: network,
      );

      expect(backup.durable.path, durable.path);
    });
  });

  test(
    'the ticked shared albums are recorded, with no album of its own',
    () async {
      await registrar().register(request(albums: {}, sharedAlbums: {'trip'}));

      final setup = (await readBackupSetup(durable, scope))!;
      expect(setup.albums, isEmpty);
      expect(setup.sharedAlbums, {'trip'});
    },
  );

  test('the_submit_port_passes_the_confirmed_choice_through', () async {
    final port = registerDeviceThrough(registrar());
    final since = DateTime(2026, 1, 5);

    await port(
      BackupOnboardingSubmission(
        scope: scope,
        choice: BackupSetupChoice(
          deviceName: 'Pixel 8',
          policy: const BackupPolicy(includeVideos: false),
          since: since,
        ),
        access: const BackupAccess(media: LibraryAccess.full, location: true),
      ),
    );

    final setup = (await readBackupSetup(durable, scope))!;
    expect(setup.policy.includeVideos, isFalse);
    expect(setup.since!.isAtSameMomentAs(since), isTrue);
    expect(setup.state, BackupSetupState.complete);
  });

  group('the albums that were chosen', () {
    File record() => File('${durable.path}/backup-setup.json');
    Map<String, Object?> written() =>
        jsonDecode(record().readAsStringSync()) as Map<String, Object?>;

    test('a_record_with_a_selection_is_version_3_and_keeps_it', () async {
      await registrar().register(request(albums: {'b', 'a'}));

      expect(written()['version'], 3);
      expect(written()['albums'], ['a', 'b']);
      expect((await readBackupSetup(durable, scope))!.albums, {'a', 'b'});
    });

    test('a_record_without_one_stays_version_1', () async {
      await registrar().register(request());

      expect(written()['version'], 1);
      expect(written(), isNot(contains('albums')));
      expect((await readBackupSetup(durable, scope))!.albums, isNull);
    });

    final wrong = <String, void Function(Map<String, Object?>)>{
      'no list in version 3': (m) => m.remove('albums'),
      'an empty list': (m) => m['albums'] = <String>[],
      'a blank id': (m) => m['albums'] = [' '],
      'not a list': (m) => m['albums'] = 'a',
      'not text': (m) => m['albums'] = [1],
      'a list in version 1': (m) => m['version'] = 1,
    };
    wrong.forEach((what, change) {
      test('a_selection_that_cannot_be_trusted_is_unreadable: $what', () async {
        await registrar().register(request(albums: {'a'}));
        final map = written();
        change(map);
        record().writeAsStringSync(jsonEncode(map));

        await expectLater(
          readBackupSetup(durable, scope),
          throwsA(isA<BackupSetupUnreadable>()),
        );
      });
    });
  });

  group('a setup that is already finished', () {
    test('is_not_registered_again_or_changed', () async {
      await registrar().register(
        request(policy: const BackupPolicy(cellular: CellularUse.photos)),
      );
      final seen = requests.length;

      final failure = await failureOf(
        () => registrar().register(
          request(name: 'Another', since: DateTime(2026)),
        ),
      );

      expect(failure.problem, BackupRegistrationProblem.alreadySetUp);
      expect(requests.length, seen, reason: 'nothing asked of Files');
      expect((await devicesOnDisk()).single.name, 'Pixel 8');
      final setup = (await readBackupSetup(durable, scope))!;
      expect(setup.policy.cellular, CellularUse.photos);
      expect(setup.since, isNull);
      expect(files.folderAt('Photos/Another'), isNull);
    });

    test(
      'a_device_of_the_ledger_with_no_setup_record_is_never_overwritten',
      () async {
        await durable.create(recursive: true);
        final ledger = await createBackupLedger(
          File('${durable.path}/$backupLedgerFileName'),
          scope,
        );
        await ledger.registerDevice(
          id: 'old',
          owner: scope,
          household: 'h-old',
          name: 'Old phone',
          createdAt: _t0,
        );
        await ledger.close();

        final failure = await failureOf(() => registrar().register(request()));

        expect(failure.problem, BackupRegistrationProblem.alreadySetUp);
        final devices = await devicesOnDisk();
        expect(devices.single.id, 'old');
        expect(devices.single.household, 'h-old');
        expect(requests, isEmpty);
        expect(File('${durable.path}/backup-setup.json').existsSync(), isFalse);
      },
    );

    test('several_devices_are_left_alone', () async {
      await durable.create(recursive: true);
      final ledger = await createBackupLedger(
        File('${durable.path}/$backupLedgerFileName'),
        scope,
      );
      for (final id in ['a', 'b']) {
        await ledger.registerDevice(
          id: id,
          owner: scope,
          household: _household,
          name: id,
          createdAt: _t0,
        );
      }
      await ledger.close();

      final failure = await failureOf(() => registrar().register(request()));

      expect(failure.problem, BackupRegistrationProblem.severalDevices);
      expect(requests, isEmpty);
      expect(await devicesOnDisk(), hasLength(2));
    });
  });

  group('an interrupted setup', () {
    test('keeps_its_device_id_and_makes_the_folder_once', () async {
      files.before = (r) async {
        if (r.method == 'POST' &&
            r.path == '/api/files/v1/folders' &&
            r.body!.containsKey('parent')) {
          throw http.ClientException('down');
        }
      };
      final first = await failureOf(() => registrar().register(request()));
      expect(first.problem, BackupRegistrationProblem.folderLater);
      expect((await devicesOnDisk()).single.id, 'dev-1');
      expect(
        (await readBackupSetup(durable, scope))!.state,
        BackupSetupState.pending,
      );
      files.before = null;

      final again = await registrar().register(request());

      expect(again.deviceId, 'dev-1', reason: 'the identity is the first one');
      expect(again.resumed, isTrue);
      expect(ids, 1, reason: 'no second id was drawn');
      expect(await devicesOnDisk(), hasLength(1));
      final folders = files.nodes.values
          .where((n) => n.kind == 'folder' && n.name == 'Pixel 8')
          .toList();
      expect(folders, hasLength(1));
      expect((await devicesOnDisk()).single.rootFolderId, folders.single.id);
      expect(
        (await readBackupSetup(durable, scope))!.state,
        BackupSetupState.complete,
      );
    });

    test(
      'a_lost_answer_for_the_folder_replays_it_instead_of_finding_it_taken',
      () async {
        var lost = true;
        files.loseResponse = (r) =>
            lost &&
            r.method == 'POST' &&
            r.path == '/api/files/v1/folders' &&
            r.body!.containsKey('parent');
        final first = await failureOf(() => registrar().register(request()));
        expect(first.problem, BackupRegistrationProblem.folderLater);
        expect(
          files.folderAt('Photos/Pixel 8'),
          isNotNull,
          reason: 'made, unseen',
        );
        lost = false;

        await registrar().register(request());

        final folders = files.nodes.values
            .where((n) => n.kind == 'folder' && n.name == 'Pixel 8')
            .toList();
        expect(folders, hasLength(1));
        expect((await devicesOnDisk()).single.rootFolderId, folders.single.id);
      },
    );

    test('before_the_ledger_has_the_device_it_still_keeps_the_id', () async {
      var failing = true;
      final first = await failureOf(
        () => registrar(
          createLedger: (file, scope) async {
            if (failing) throw const FileSystemException('disk');
            return createBackupLedger(file, scope);
          },
        ).register(request()),
      );
      expect(first.problem, BackupRegistrationProblem.ledgerUnreadable);
      expect(requests, isEmpty, reason: 'nothing reached Files');
      failing = false;

      final again = await registrar().register(request());

      expect(again.deviceId, 'dev-1');
      expect((await devicesOnDisk()).single.id, 'dev-1');
    });

    test('the_latest_confirmation_wins_for_name_policy_and_day', () async {
      files.before = (r) async {
        if (r.method == 'POST' &&
            r.path == '/api/files/v1/folders' &&
            r.body!.containsKey('parent')) {
          throw http.ClientException('down');
        }
      };
      await failureOf(
        () => registrar().register(
          request(name: 'Old name', since: DateTime(2026)),
        ),
      );
      files.before = null;

      await registrar().register(
        request(
          name: 'New name',
          policy: const BackupPolicy(cellular: CellularUse.photosAndVideos),
        ),
      );

      final devices = await devicesOnDisk();
      expect(devices.single.name, 'New name');
      expect(files.folderAt('Photos/New name'), isNotNull);
      expect(files.folderAt('Photos/Old name'), isNull);
      final setup = (await readBackupSetup(durable, scope))!;
      expect(setup.deviceName, 'New name');
      expect(setup.policy.cellular, CellularUse.photosAndVideos);
      expect(setup.since, isNull);
    });

    test(
      'a_household_that_changed_since_is_refused_and_nothing_is_overwritten',
      () async {
        files.before = (r) async {
          if (r.method == 'POST' &&
              r.path == '/api/files/v1/folders' &&
              r.body!.containsKey('parent')) {
            throw http.ClientException('down');
          }
        };
        await failureOf(() => registrar().register(request()));
        files.before = null;
        household = 'stube:core:household:other';
        final other = await sessionFor(bound: household);
        final seen = requests.length;

        final failure = await failureOf(
          () => registrar(as: other).register(request()),
        );

        expect(failure.problem, BackupRegistrationProblem.householdChanged);
        expect(requests.length, seen);
        expect((await devicesOnDisk()).single.household, _household);
      },
    );
  });

  group('a folder that is already there', () {
    test('is_never_used_and_a_new_name_can_be_tried', () async {
      final taken = files.addFolder('Photos', parent: files.root.id);
      final theirs = files.addFolder('Pixel 8', parent: taken.id);

      final failure = await failureOf(() => registrar().register(request()));

      expect(failure.problem, BackupRegistrationProblem.folderNameTaken);
      expect(failure.reason, 'folder-name-taken');
      expect((await devicesOnDisk()).single.rootFolderId, isNull);
      expect(files.filesIn(theirs.id), isEmpty);
      expect(
        (await readBackupSetup(durable, scope))!.state,
        BackupSetupState.pending,
      );

      final done = await registrar().register(request(name: 'Pixel 8 (new)'));

      expect(done.deviceId, 'dev-1');
      expect(files.folderAt('Photos/Pixel 8 (new)'), isNotNull);
      expect((await devicesOnDisk()).single.name, 'Pixel 8 (new)');
    });

    test('a_shared_folder_above_it_stops_the_setup_and_is_not_bound', () async {
      final photos = files.addFolder('Photos', parent: files.root.id);
      files.grants.add(photos.id);

      final failure = await failureOf(() => registrar().register(request()));

      expect(failure.problem, BackupRegistrationProblem.folderBlocked);
      expect(failure.reason, 'backup-folder-shared');
      expect((await devicesOnDisk()).single.rootFolderId, isNull);
      expect(
        (await readBackupSetup(durable, scope))!.state,
        BackupSetupState.pending,
      );
    });
  });

  group('before any side effect', () {
    void expectUntouched() {
      expect(requests, isEmpty);
      expect(nothingOnDisk(), isTrue, reason: 'no folder, ledger or record');
    }

    test('a_session_that_has_ended', () async {
      current = false;

      final failure = await failureOf(() => registrar().register(request()));

      expect(failure.problem, BackupRegistrationProblem.sessionEnded);
      expectUntouched();
    });

    test('a_session_that_ends_while_the_household_is_read', () async {
      final gate = Completer<void>();
      final reading = Completer<void>();
      final running = failureOf(
        () => registrar(
          currentHousehold: () async {
            reading.complete();
            await gate.future;
            return household;
          },
        ).register(request()),
      );
      await reading.future;

      current = false;
      gate.complete();
      final failure = await running;

      expect(failure.problem, BackupRegistrationProblem.sessionEnded);
      expectUntouched();
    });

    test('a_household_nobody_can_name', () async {
      for (final read in <Future<String?> Function()>[
        () async => null,
        () async => '',
        () async => throw http.ClientException('down'),
      ]) {
        final failure = await failureOf(
          () => registrar(currentHousehold: read).register(request()),
        );

        expect(failure.problem, BackupRegistrationProblem.householdUnknown);
        expectUntouched();
      }
    });

    test('a_household_other_than_the_one_the_session_is_bound_to', () async {
      household = 'stube:core:household:other';

      final failure = await failureOf(() => registrar().register(request()));

      expect(failure.problem, BackupRegistrationProblem.householdChanged);
      expectUntouched();
    });

    test('a_session_not_bound_to_a_household_is_refused', () async {
      for (final bound in [null, '', '   ']) {
        final unbound = await sessionFor(bound: bound);

        final failure = await failureOf(
          () => registrar(as: unbound).register(request()),
        );

        expect(failure.problem, BackupRegistrationProblem.householdUnknown);
        expectUntouched();
      }
    });

    test('a_household_that_is_only_blank', () async {
      final failure = await failureOf(
        () => registrar(currentHousehold: () async => '  ').register(request()),
      );

      expect(failure.problem, BackupRegistrationProblem.householdUnknown);
      expectUntouched();
    });

    test('an_account_other_than_the_session_s', () async {
      final failure = await failureOf(
        () => registrar().register(
          request(
            onScope: backupScopeFor(_origin, 'stube:identity:account:bo'),
          ),
        ),
      );

      expect(failure.problem, BackupRegistrationProblem.otherAccount);
      expectUntouched();
    });

    test('a_server_other_than_the_session_s', () async {
      final failure = await failureOf(
        () => registrar().register(
          request(
            onScope: backupScopeFor(Uri.parse('https://other.test'), _account),
          ),
        ),
      );

      expect(failure.problem, BackupRegistrationProblem.otherAccount);
      expectUntouched();
    });

    for (final name in [
      '',
      '   ',
      'a/b',
      r'a\b',
      '.',
      '..',
      'a\u0000b',
      'a\u0085b',
      'a\u007fb',
      'é' * 128,
      'e\u0301' * 128,
    ]) {
      test('a_name_that_is_not_a_folder_name: ${jsonEncode(name)}', () async {
        final failure = await failureOf(
          () => registrar().register(request(name: name)),
        );

        expect(failure.problem, BackupRegistrationProblem.invalidName);
        expectUntouched();
      });
    }

    test('a_name_at_the_byte_limit_is_a_folder_name_in_nfc_form', () async {
      expect(isDeviceFolderName('a${'é' * 127}'), isTrue, reason: '255 bytes');
      expect(isDeviceFolderName('é' * 128), isFalse, reason: '256 bytes');
      expect(
        isDeviceFolderName('e\u0301' * 127),
        isTrue,
        reason: 'counted once composed: 254 bytes',
      );
      expect(isDeviceFolderName(' Pixel'), isFalse);
    });

    test('a_session_that_ends_after_the_ledger_but_before_files', () async {
      final failure = await failureOf(
        () => registrar(
          createLedger: (file, scope) async {
            final ledger = await createBackupLedger(file, scope);
            current = false;
            return ledger;
          },
        ).register(request()),
      );

      expect(failure.problem, BackupRegistrationProblem.sessionEnded);
      expect(requests, isEmpty, reason: 'nothing was asked of Files');
      expect(files.folderAt('Photos'), isNull);
      expect(
        (await readBackupSetup(durable, scope))!.state,
        BackupSetupState.pending,
      );
    });
  });

  group('what is on disk', () {
    test('a_setup_record_that_cannot_be_read_is_refused_and_kept', () async {
      for (final bytes in ['not json', '[]', '{"version":9}', '{}']) {
        await durable.create(recursive: true);
        final file = File('${durable.path}/backup-setup.json')
          ..writeAsStringSync(bytes);

        final failure = await failureOf(() => registrar().register(request()));

        expect(failure.problem, BackupRegistrationProblem.setupUnreadable);
        expect(file.readAsStringSync(), bytes, reason: 'not overwritten');
        expect(requests, isEmpty);
        file.deleteSync();
      }
    });

    test('a_record_of_another_account_is_refused', () async {
      await registrar().register(request());
      final file = File('${durable.path}/backup-setup.json');
      final map = jsonDecode(file.readAsStringSync()) as Map<String, Object?>;
      map['account'] = 'stube:identity:account:bo';
      file.writeAsStringSync(jsonEncode(map));

      expect(
        () => readBackupSetup(durable, scope),
        throwsA(isA<BackupSetupUnreadable>()),
      );
      final failure = await failureOf(() => registrar().register(request()));
      expect(failure.problem, BackupRegistrationProblem.setupUnreadable);
    });

    test('a_link_where_the_record_should_be_is_not_followed', () async {
      await durable.create(recursive: true);
      final target = File('${dir.path}/elsewhere.json')..writeAsStringSync('x');
      Link('${durable.path}/backup-setup.json').createSync(target.path);

      final failure = await failureOf(() => registrar().register(request()));

      expect(failure.problem, BackupRegistrationProblem.setupUnreadable);
      expect(target.readAsStringSync(), 'x');
    });

    test('a_link_where_the_ledger_should_be_is_not_followed', () async {
      await durable.create(recursive: true);
      final target = File('${dir.path}/elsewhere.sqlite')
        ..writeAsStringSync('x');
      Link('${durable.path}/$backupLedgerFileName').createSync(target.path);

      final failure = await failureOf(() => registrar().register(request()));

      expect(failure.problem, BackupRegistrationProblem.ledgerUnreadable);
      expect(target.readAsStringSync(), 'x');
      expect(requests, isEmpty);
    });

    test('a_ledger_of_another_account_is_refused', () async {
      await durable.create(recursive: true);
      final other = await createBackupLedger(
        File('${durable.path}/$backupLedgerFileName'),
        backupScopeFor(_origin, 'stube:identity:account:bo'),
      );
      await other.registerDevice(
        id: 'x',
        owner: backupScopeFor(_origin, 'stube:identity:account:bo'),
        household: _household,
        name: 'x',
        createdAt: _t0,
      );
      await other.close();

      final failure = await failureOf(() => registrar().register(request()));

      expect(failure.problem, BackupRegistrationProblem.ledgerUnreadable);
      expect(requests, isEmpty);
    });

    test('a_run_that_holds_the_lock_is_not_disturbed', () async {
      await durable.create(recursive: true);
      final held = (await BackupRun.tryStart(backupLockFile(durable)))!;
      addTearDown(held.finish);

      final failure = await failureOf(() => registrar().register(request()));

      expect(failure.problem, BackupRegistrationProblem.backupBusy);
      expect(requests, isEmpty);
      expect(
        File('${durable.path}/$backupLedgerFileName').existsSync(),
        isFalse,
      );
    });

    test('two_registrations_at_once_make_one_device', () async {
      final both = await Future.wait([
        registrar()
            .register(request())
            .then<Object>((v) => v, onError: (Object e) => e),
        registrar()
            .register(request())
            .then<Object>((v) => v, onError: (Object e) => e),
      ]);

      expect(both.whereType<BackupRegistered>(), hasLength(1));
      expect(
        both.whereType<BackupRegistrationFailure>().single.problem,
        BackupRegistrationProblem.backupBusy,
      );
      expect(await devicesOnDisk(), hasLength(1));
    });
  });
  group('a ledger that is not the one of this setup', () {
    File setupFile() => File('${durable.path}/backup-setup.json');

    Future<void> pendingSetup({
      String id = 'dev-1',
      String household = _household,
      Map<String, Object?> extra = const {},
    }) async {
      await durable.create(recursive: true);
      setupFile().writeAsStringSync(
        jsonEncode({
          'version': 1,
          'state': 'pending',
          'server': scope.server,
          'account': scope.account,
          'deviceId': id,
          'deviceName': 'Pixel 8',
          'household': household,
          'policy': {
            'cellular': 'never',
            'pauseOnBatterySaver': true,
            'onlyWhileCharging': false,
            'includeVideos': true,
          },
          'since': null,
          'confirmedAt': _t0.millisecondsSinceEpoch,
          ...extra,
        }),
      );
    }

    test(
      'the_same_id_in_another_household_is_refused_before_any_write',
      () async {
        await pendingSetup();
        final ledger = await createBackupLedger(
          File('${durable.path}/$backupLedgerFileName'),
          scope,
        );
        await ledger.registerDevice(
          id: 'dev-1',
          owner: scope,
          household: 'stube:core:household:someone-else',
          name: 'Pixel 8',
          createdAt: _t0,
        );
        await ledger.close();
        final record = setupFile().readAsStringSync();

        final failure = await failureOf(() => registrar().register(request()));

        expect(failure.problem, BackupRegistrationProblem.householdChanged);
        expect(requests, isEmpty, reason: 'nothing was asked of Files');
        expect(setupFile().readAsStringSync(), record, reason: 'not rewritten');
        final devices = await devicesOnDisk();
        expect(devices.single.household, 'stube:core:household:someone-else');
        expect(devices.single.rootFolderId, isNull);
      },
    );
  });

  group('a session that ends while the setup is under way', () {
    File setupFile() => File('${durable.path}/backup-setup.json');

    List<File> temporaries() => durable.existsSync()
        ? durable
              .listSync()
              .whereType<File>()
              .where((f) => f.path.endsWith('.tmp'))
              .toList()
        : [];

    test('while_the_devices_are_read_nothing_is_inserted', () async {
      final gate = _Gate();
      final running = failureOf(
        () => registrar(
          createLedger: (file, scope) async {
            final ledger = await BackupLedger.open(
              NativeDatabase(file).interceptWith(gate),
              scope,
            );
            gate.holdSelects = (sql) => sql.contains('"device"');
            return ledger;
          },
        ).register(request()),
      );
      await gate.reached.future;

      current = false;
      gate.release.complete();
      final failure = await running;

      expect(failure.problem, BackupRegistrationProblem.sessionEnded);
      expect(await devicesOnDisk(), isEmpty, reason: 'no device was inserted');
      expect(requests, isEmpty);
      expect(
        (await readBackupSetup(durable, scope))!.state,
        BackupSetupState.pending,
      );
    });

    test(
      'while_the_record_is_replaced_the_old_one_stays_and_no_temporary',
      () async {
        var sawTemporary = false;
        final failure = await failureOf(
          () => registrar(
            isCurrent: () {
              if (temporaries().isNotEmpty) {
                sawTemporary = true;
                return false;
              }
              return current;
            },
          ).register(request()),
        );

        expect(failure.problem, BackupRegistrationProblem.sessionEnded);
        expect(
          sawTemporary,
          isTrue,
          reason: 'checked between write and rename',
        );
        expect(setupFile().existsSync(), isFalse, reason: 'nothing published');
        expect(temporaries(), isEmpty);
        expect(requests, isEmpty);
      },
    );

    test(
      'before_the_final_publish_a_finished_setup_is_never_recorded',
      () async {
        var sawSecondWrite = false;
        final failure = await failureOf(
          () => registrar(
            isCurrent: () {
              // The first write found no record; the second one replaces the pending one.
              if (setupFile().existsSync() && temporaries().isNotEmpty) {
                sawSecondWrite = true;
                return false;
              }
              return current;
            },
          ).register(request()),
        );

        expect(failure.problem, BackupRegistrationProblem.sessionEnded);
        expect(sawSecondWrite, isTrue);
        final setup = (await readBackupSetup(durable, scope))!;
        expect(setup.state, BackupSetupState.pending, reason: 'not complete');
        expect(temporaries(), isEmpty);
        expect(files.folderAt('Photos/Pixel 8'), isNotNull, reason: 'made');

        final done = await registrar().register(request());
        expect(done.deviceId, setup.deviceId);
        expect(done.resumed, isTrue);
        expect(await devicesOnDisk(), hasLength(1));
        expect(
          (await readBackupSetup(durable, scope))!.state,
          BackupSetupState.complete,
        );
      },
    );

    test('a_session_that_ended_outranks_a_folder_call_that_failed', () async {
      files.before = (r) async {
        if (r.method == 'POST' && r.path == '/api/files/v1/folders') {
          current = false;
          throw http.ClientException('down');
        }
      };

      final failure = await failureOf(() => registrar().register(request()));

      expect(failure.problem, BackupRegistrationProblem.sessionEnded);
      expect(
        (await readBackupSetup(durable, scope))!.state,
        BackupSetupState.pending,
      );
    });

    test('while_the_folder_is_made_the_setup_is_not_completed', () async {
      files.before = (seen) async {
        if (seen.method == 'POST' && seen.path == '/api/files/v1/folders') {
          current = false;
        }
      };

      final failure = await failureOf(() => registrar().register(request()));

      expect(failure.problem, BackupRegistrationProblem.sessionEnded);
      expect(
        (await readBackupSetup(durable, scope))!.state,
        BackupSetupState.pending,
      );
    });
  });

  group('the setup record is written safely', () {
    const taken = '0123456789abcdef';
    late File outside;

    setUp(() {
      outside = File('${dir.path}/outside.txt')..writeAsStringSync('sentinel');
    });

    List<String> names() =>
        durable.listSync().map((e) => e.path.split('/').last).toList()..sort();

    // The session checks of a registration, in order: 1 at the start, 2 after the household was
    // read, 3 before the clean-up of leftovers, 4 before the record is first written.
    bool Function() atCheck(int n, {void Function()? act, bool end = false}) {
      var seen = 0;
      return () {
        if (++seen != n) return current;
        act?.call();
        return !end;
      };
    }

    test('entries_that_are_not_its_own_temporary_files_stay', () async {
      await durable.create(recursive: true);
      final plain = <String, String>{
        'backup-setup.json.tmp': 'a',
        'backup-setup.json.0123456789ABCDEF.tmp': 'b',
        'backup-setup.json.0123456789abcde.tmp': 'c',
        'backup-setup.json.0123456789abcdef0.tmp': 'd',
        'backup-setup.json.0123456789abcdef.tmp.bak': 'e',
        'backup-setup.json.0123456789abcdeg.tmp': 'f',
        'other.0123456789abcdef.tmp': 'g',
        'notes.tmp': 'h',
      };
      plain.forEach(
        (name, text) => File('${durable.path}/$name').writeAsStringSync(text),
      );
      Directory('${durable.path}/backup-setup.json.fedcba9876543210.tmp')
          .createSync();
      Link('${durable.path}/backup-setup.json.00112233aabbccdd.tmp')
          .createSync(outside.path);

      await registrar().register(request());

      plain.forEach(
        (name, text) => expect(
          File('${durable.path}/$name').readAsStringSync(),
          text,
          reason: name,
        ),
      );
      expect(
        Directory('${durable.path}/backup-setup.json.fedcba9876543210.tmp')
            .existsSync(),
        isTrue,
        reason: 'an empty folder is not a temporary file',
      );
      expect(
        FileSystemEntity.typeSync(
          '${durable.path}/backup-setup.json.00112233aabbccdd.tmp',
          followLinks: false,
        ),
        FileSystemEntityType.link,
        reason: 'a link is never followed or removed',
      );
      expect(outside.readAsStringSync(), 'sentinel');
      expect(
        (await readBackupSetup(durable, scope))!.state,
        BackupSetupState.complete,
      );
    });

    test('a_genuine_stale_temporary_file_is_removed', () async {
      await durable.create(recursive: true);
      File('${durable.path}/backup-setup.json.$taken.tmp')
          .writeAsStringSync('{"half');

      await registrar().register(request());

      expect(names(), ['backup-setup.json', backupLedgerFileName]);
    });

    test('the_sweep_waits_for_the_session', () async {
      await durable.create(recursive: true);
      final stale = File('${durable.path}/backup-setup.json.$taken.tmp')
        ..writeAsStringSync('{"half');

      final failure = await failureOf(
        () => registrar(isCurrent: atCheck(3, end: true)).register(request()),
      );

      expect(failure.problem, BackupRegistrationProblem.sessionEnded);
      expect(stale.readAsStringSync(), '{"half', reason: 'not swept');
      expect(requests, isEmpty);
    });

    for (final kind in ['a file', 'a link', 'a folder']) {
      test('a_name_taken_after_the_sweep_is_left_as_it_was: $kind', () async {
        final path = '${durable.path}/backup-setup.json.$taken.tmp';
        final failure = await failureOf(
          () => registrar(
            temporaryToken: () => taken,
            isCurrent: atCheck(
              4,
              act: () {
                switch (kind) {
                  case 'a file':
                    File(path).writeAsStringSync('theirs');
                  case 'a link':
                    Link(path).createSync(outside.path);
                  default:
                    Directory(path).createSync();
                }
              },
            ),
          ).register(request()),
        );

        expect(failure.problem, BackupRegistrationProblem.storage);
        expect(requests, isEmpty);
        expect(
          FileSystemEntity.typeSync(path, followLinks: false),
          switch (kind) {
            'a file' => FileSystemEntityType.file,
            'a link' => FileSystemEntityType.link,
            _ => FileSystemEntityType.directory,
          },
          reason: 'still there, not replaced or removed',
        );
        if (kind == 'a file') {
          expect(File(path).readAsStringSync(), 'theirs');
        }
        expect(outside.readAsStringSync(), 'sentinel');
        expect(File('${durable.path}/backup-setup.json').existsSync(), isFalse);
      });
    }

    test('a_temporary_file_it_made_is_removed_when_the_write_fails', () async {
      var sawTemporary = false;
      final failure = await failureOf(
        () => registrar(
          isCurrent: () {
            sawTemporary =
                sawTemporary ||
                (durable.existsSync() &&
                    durable.listSync().any(
                      (e) => e.path.endsWith('.$taken.tmp'),
                    ));
            return !sawTemporary;
          },
          temporaryToken: () => taken,
        ).register(request()),
      );

      expect(failure.problem, BackupRegistrationProblem.sessionEnded);
      expect(sawTemporary, isTrue);
      expect(
        File('${durable.path}/backup-setup.json.$taken.tmp').existsSync(),
        isFalse,
      );
      expect(File('${durable.path}/backup-setup.json').existsSync(), isFalse);
    });

    test(
      'a_token_that_is_not_sixteen_lowercase_hex_digits_is_refused',
      () async {
        for (final token in [
          'fixed',
          '',
          '0123456789ABCDEF',
          '../etc/passwd0',
        ]) {
          final failure = await failureOf(
            () => registrar(temporaryToken: () => token).register(request()),
          );

          expect(failure.problem, BackupRegistrationProblem.storage);
          expect(requests, isEmpty);
        }
      },
    );
  });

  group('a setup record that is not one this build wrote', () {
    Future<Map<String, Object?>> finished() async {
      await registrar().register(request());
      return jsonDecode(
        File('${durable.path}/backup-setup.json').readAsStringSync(),
      ) as Map<String, Object?>;
    }

    final tampered = <String, void Function(Map<String, Object?>)>{
      'no since key': (m) => m.remove('since'),
      'since text': (m) => m['since'] = 'today',
      'device id with a slash': (m) => m['deviceId'] = 'a/b',
      'device id that climbs': (m) => m['deviceId'] = '../x',
      'device id with a space': (m) => m['deviceId'] = 'a b',
      'device id too long': (m) => m['deviceId'] = 'x' * 65,
      'blank device id': (m) => m['deviceId'] = ' ',
      'name that climbs': (m) => m['deviceName'] = '..',
      'name with a slash': (m) => m['deviceName'] = 'a/b',
      'name with a backslash': (m) => m['deviceName'] = r'a\b',
      'name with a control character': (m) => m['deviceName'] = 'a\u0085b',
      'name with spaces around it': (m) => m['deviceName'] = ' Pixel 8',
      'name over 255 bytes': (m) => m['deviceName'] = 'é' * 128,
      'blank household': (m) => m['household'] = '  ',
      'unknown state': (m) => m['state'] = 'done',
      'no policy': (m) => m.remove('policy'),
    };
    tampered.forEach((what, change) {
      test('is_refused_and_kept: $what', () async {
        final record = await finished();
        change(record);
        final file = File('${durable.path}/backup-setup.json')
          ..writeAsStringSync(jsonEncode(record));
        final bytes = file.readAsStringSync();
        requests.clear();

        await expectLater(
          readBackupSetup(durable, scope),
          throwsA(isA<BackupSetupUnreadable>()),
        );
        final failure = await failureOf(() => registrar().register(request()));

        expect(failure.problem, BackupRegistrationProblem.setupUnreadable);
        expect(file.readAsStringSync(), bytes);
        expect(requests, isEmpty);
      });
    });

    test('an_explicit_null_since_is_all_time', () async {
      await registrar().register(request());

      final record = jsonDecode(
        File('${durable.path}/backup-setup.json').readAsStringSync(),
      ) as Map<String, Object?>;
      expect(record.containsKey('since'), isTrue);
      expect(record['since'], isNull);
      expect((await readBackupSetup(durable, scope))!.since, isNull);
    });
  });

  group('a database that fails', () {
    test(
      'writing_the_device_leaves_a_pending_setup_that_a_restart_finishes',
      () async {
        final gate = _Gate()..failInsert = (sql) => sql.contains('"device"');
        final failure = await failureOf(
          () => registrar(
            createLedger: (file, scope) => BackupLedger.open(
              NativeDatabase(file).interceptWith(gate),
              scope,
            ),
          ).register(request()),
        );

        expect(failure.problem, BackupRegistrationProblem.ledgerUnreadable);
        expect(requests, isEmpty);
        final pending = (await readBackupSetup(durable, scope))!;
        expect(pending.state, BackupSetupState.pending);
        expect(await devicesOnDisk(), isEmpty);

        final done = await registrar().register(request());

        expect(done.deviceId, pending.deviceId);
        expect(done.resumed, isTrue);
        expect(ids, 1, reason: 'one id was ever drawn');
        expect((await devicesOnDisk()).single.rootFolderId, isNotNull);
        expect(
          (await readBackupSetup(durable, scope))!.state,
          BackupSetupState.complete,
        );
      },
    );

    test(
      'reading_the_devices_is_a_failure_of_the_ledger_and_changes_nothing',
      () async {
        await registrar().register(request());
        File('${durable.path}/backup-setup.json').deleteSync();
        final gate = _Gate()..failSelect = (sql) => sql.contains('"device"');

        final failure = await failureOf(
          () => registrar(
            createLedger: (file, scope) => BackupLedger.open(
              NativeDatabase(file).interceptWith(gate),
              scope,
            ),
          ).register(request()),
        );

        expect(failure.problem, BackupRegistrationProblem.ledgerUnreadable);
        expect(
          File('${durable.path}/backup-setup.json').existsSync(),
          isFalse,
          reason: 'no record was written before the ledger was understood',
        );
      },
    );
  });
}

final class _Gate extends QueryInterceptor {
  bool Function(String sql)? failSelect;
  bool Function(String sql)? failInsert;
  bool Function(String sql)? holdSelects;
  final reached = Completer<void>();
  final release = Completer<void>();

  @override
  Future<List<Map<String, Object?>>> runSelect(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) async {
    if (failSelect?.call(statement) ?? false) throw StateError('disk read');
    if (holdSelects?.call(statement) ?? false) {
      holdSelects = null;
      reached.complete();
      await release.future;
    }
    return super.runSelect(executor, statement, args);
  }

  @override
  Future<int> runInsert(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) {
    if (failInsert?.call(statement) ?? false) throw StateError('disk write');
    return super.runInsert(executor, statement, args);
  }
}
