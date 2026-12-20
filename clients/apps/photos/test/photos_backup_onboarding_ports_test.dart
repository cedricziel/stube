// The onboarding flow on the ports Photos composes (mobile-apps 17.1): the real library adapters
// over a synthetic library, the real registrar over a real ledger file in a temporary folder and
// the Files fake, and a start the test holds. No platform, no prompt, no photo bytes, no network
// beyond the fake. The flow is the real widget; the account, the access and the session change
// under it exactly where each test says.

import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/backup_access_request.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/ledger_file.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/photos_backup_onboarding.dart';
import 'package:photos/photos_backup_onboarding_library.dart';
import 'package:photos/photos_backup_onboarding_ports.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/support/fake_files_server.dart';
import 'support/app_fixture.dart' show FakeSecrets, settleOrFail;
import 'support/onboarding_library_fakes.dart';

final _origin = Uri.parse('https://home.example.test');
const _account = 'stube:identity:account:alex';
const _household = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008';
final _t0 = DateTime.utc(2026, 3, 1, 12);

final _allow = find.byKey(const ValueKey('photos-backup-onboarding-allow'));
final _skip = find.byKey(const ValueKey('photos-backup-onboarding-skip'));
final _formSkip = find.byKey(const ValueKey('photos-backup-setup-skip'));
final _submit = find.byKey(const ValueKey('photos-backup-setup-submit'));
final _name = find.byKey(const ValueKey('photos-backup-setup-name'));
final _startAgain = find.byKey(
  const ValueKey('photos-backup-onboarding-start-again'),
);
final _failedSetUp = find.textContaining('could not be set up');
final _failedStart = find.textContaining('first backup did not start');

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
  late HeldLibrary library;
  late HeldLocation location;
  late HeldRequester requester;
  late HeldSettings settings;
  late List<BackupOnboardingOutcome> finished;
  late List<BackupOnboardingSubmission> starts;
  AccountScope? signedIn;
  void Function(http.BaseRequest request)? onNetwork;
  String? household;
  Object? startFailure;
  var ids = 0;
  var tokens = 0;

  Future<AccountSession> sessionFor() async {
    final manager = TokenManager.forAccount(
      secrets: FakeSecrets(),
      accountId: _account,
      server: _origin,
      tokenEndpoint: Uri.parse('https://home.example.test/token'),
      clientId: 'stube-app-photos',
      lockDirectory: locks,
      httpClient: MockClient((_) async => http.Response('{}', 500)),
    );
    await manager.adopt(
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
      tokens: manager,
    );
  }

  BackupRegistrar registrar() => BackupRegistrar(
    session: session,
    directories: directories,
    isCurrent: () => true,
    onAuthenticationFailure: (_) async {},
    httpClient: network,
    currentHousehold: () async => household,
    newDeviceId: () => 'dev-${++ids}',
    clock: () => _t0,
    createLedger: createBackupLedger,
    temporaryToken: () => (++tokens).toRadixString(16).padLeft(16, '0'),
  );

  PhotosBackupOnboardingLibrary library_() => PhotosBackupOnboardingLibrary(
    access: BackupAccessFlow(
      source: library,
      location: location,
      requester: requester,
    ),
    source: library,
    settings: settings,
    currentScope: () => signedIn,
  );

  PhotosBackupOnboardingPorts compose({
    BackupRegistrar? Function(AccountScope scope)? registrarFor,
  }) => composeBackupOnboardingPorts(
    library: library_(),
    registrarFor: registrarFor ?? (s) => s == scope ? registrar() : null,
    startFirstRun: (submission) async {
      starts.add(submission);
      if (startFailure case final failure?) throw failure;
    },
  );

  Future<List<DeviceRow>> devicesOnDisk(WidgetTester tester) async =>
      (await tester.runAsync(() async {
        final ledger = await openExistingBackupLedger(
          File('${durable.path}/$backupLedgerFileName'),
          scope,
        );
        try {
          return await ledger.devices();
        } finally {
          await ledger.close();
        }
      }))!;

  bool nothingOnDisk() =>
      !Directory(directories.directoryFor(_origin, _account).path).existsSync();

  void tall(WidgetTester tester) {
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
  }

  Future<void> show(
    WidgetTester tester,
    PhotosBackupOnboardingPorts ports, {
    required Finder until,
  }) async {
    tall(tester);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: PhotosBackupOnboarding(
            scope: scope,
            ports: ports,
            onFinished: finished.add,
          ),
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () => until.evaluate().isNotEmpty,
      what: 'the first screen',
    );
  }

  Future<void> waitFor(WidgetTester tester, Finder finder, String what) =>
      settleOrFail(
        tester,
        done: () => finder.evaluate().isNotEmpty,
        what: what,
      );

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('ports');
    locks = Directory('${dir.path}/locks')..createSync();
    directories = AccountDirectories(Directory('${dir.path}/app'));
    durable = directories.durableFor(_origin, _account);
    scope = backupScopeFor(_origin, _account);
    session = await sessionFor();
    files = FakeFilesServer();
    requests = [];
    onNetwork = null;
    network = MockClient.streaming((request, body) async {
      requests.add(request);
      onNetwork?.call(request);
      return files.client.send(
        http.Request(request.method, request.url)
          ..headers.addAll(request.headers)
          ..bodyBytes = await body.toBytes(),
      );
    });
    library = HeldLibrary([
      photoAsset('a', DateTime.utc(2026, 3, 1)),
      videoAsset('b', DateTime.utc(2026, 2, 1)),
    ]);
    location = HeldLocation();
    requester = HeldRequester(() => library.level = LibraryAccess.full);
    settings = HeldSettings();
    signedIn = scope;
    household = _household;
    startFailure = null;
    finished = [];
    starts = [];
    ids = 0;
    tokens = 0;
  });
  tearDown(() => dir.delete(recursive: true));

  test('building the ports touches nothing', () {
    compose();

    expect(library.accessReads, 0);
    expect(library.enumerations, 0);
    expect(requester.requests, 0);
    expect(settings.opened, 0);
    expect(location.reads, 0);
    expect(requests, isEmpty);
    expect(nothingOnDisk(), isTrue);
    expect(starts, isEmpty);
  });

  testWidgets('from the explanation to a registered device and an accepted '
      'start', (tester) async {
    library.level = LibraryAccess.notDetermined;
    await show(tester, compose(), until: _allow);
    expect(requester.requests, 0, reason: 'it only looked');

    await tester.tap(_allow);
    await tester.pump();
    await waitFor(tester, _submit, 'the form');
    expect(requester.requests, 1);
    await tester.tap(_submit);
    await tester.pump();
    await settleOrFail(
      tester,
      done: () => finished.isNotEmpty,
      what: 'the flow to finish',
    );

    expect(finished, [BackupOnboardingOutcome.setUp]);
    final device = (await devicesOnDisk(tester)).single;
    expect(device.name, 'Android device');
    expect(files.folderAt('Photos/Android device'), isNotNull);
    expect(starts.single.choice.deviceName, 'Android device');
    expect(starts.single.scope, scope);
    expect(library.opens, 0, reason: 'no photo bytes');
    expect(library.enumerations, 1, reason: 'one count, for the form');
  });

  group('skipping', () {
    for (final (label, level, key) in [
      ('before being asked', LibraryAccess.notDetermined, _skip),
      ('when denied', LibraryAccess.denied, _skip),
      ('from the form', LibraryAccess.full, _formSkip),
    ]) {
      testWidgets('$label prompts nothing and registers nothing', (
        tester,
      ) async {
        library.level = level;
        await show(
          tester,
          compose(),
          until: level == LibraryAccess.full ? _submit : key,
        );
        await tester.tap(key);
        await tester.pump();

        expect(finished, [BackupOnboardingOutcome.skipped]);
        expect(requester.requests, 0);
        expect(requests, isEmpty);
        expect(nothingOnDisk(), isTrue);
        expect(starts, isEmpty);
        expect(library.opens, 0);
        if (level != LibraryAccess.full) {
          expect(library.enumerations, 0, reason: 'nothing scanned');
        }
      });
    }
  });

  group('before the registration', () {
    testWidgets('access withdrawn: nothing is registered, and a retry once it '
        'is back registers once', (tester) async {
      await show(tester, compose(), until: _submit);

      library.level = LibraryAccess.denied;
      await tester.tap(_submit);
      await tester.pump();
      await waitFor(tester, _failedSetUp, 'the failed submit');

      expect(requests, isEmpty);
      expect(nothingOnDisk(), isTrue);
      expect(starts, isEmpty);
      expect(requester.requests, 0, reason: 'it never prompts to recover');
      expect(finished, isEmpty);

      library.level = LibraryAccess.limited;
      await tester.tap(_submit);
      await tester.pump();
      await settleOrFail(
        tester,
        done: () => finished.isNotEmpty,
        what: 'the flow to finish',
      );

      expect((await devicesOnDisk(tester)), hasLength(1));
      expect(starts, hasLength(1));
      expect(ids, 1);
    });

    testWidgets('the account changed: nothing is registered', (tester) async {
      await show(tester, compose(), until: _submit);

      signedIn = null; // signed out under the open page
      await tester.tap(_submit);
      await tester.pump();
      await waitFor(tester, _failedSetUp, 'the failed submit');

      expect(requests, isEmpty);
      expect(nothingOnDisk(), isTrue);
      expect(starts, isEmpty);
    });

    testWidgets('no registrar for the account: nothing is registered', (
      tester,
    ) async {
      await show(tester, compose(registrarFor: (_) => null), until: _submit);

      await tester.tap(_submit);
      await tester.pump();
      await waitFor(tester, _failedSetUp, 'the failed submit');

      expect(requests, isEmpty);
      expect(nothingOnDisk(), isTrue);
      expect(starts, isEmpty);
    });

    testWidgets('a registration that fails starts nothing; the form stays '
        'editable and registers what it then holds', (tester) async {
      household = null; // the household cannot be told
      await show(tester, compose(), until: _submit);

      await tester.tap(_submit);
      await tester.pump();
      await waitFor(tester, _failedSetUp, 'the failed submit');
      expect(starts, isEmpty);
      expect(finished, isEmpty);
      expect(ids, 0, reason: 'no device identity was made');

      household = _household;
      await tester.enterText(_name, 'Kitchen tablet');
      await tester.tap(_submit);
      await tester.pump();
      await settleOrFail(
        tester,
        done: () => finished.isNotEmpty,
        what: 'the flow to finish',
      );

      final device = (await devicesOnDisk(tester)).single;
      expect(device.name, 'Kitchen tablet');
      expect(files.folderAt('Photos/Kitchen tablet'), isNotNull);
      expect(starts.single.choice.deviceName, 'Kitchen tablet');
    });
  });

  group('between the registration and the first run', () {
    /// Runs [change] when the registration reaches Files: after the device is made, before the
    /// start is asked for.
    void duringRegistration(void Function() change) {
      var done = false;
      onNetwork = (request) {
        if (done) return;
        done = true;
        change();
      };
    }

    testWidgets('access withdrawn: the device stays registered, no run starts, '
        'and the retry starts it without registering again', (tester) async {
      await show(tester, compose(), until: _submit);
      duringRegistration(() => library.level = LibraryAccess.denied);

      await tester.tap(_submit);
      await tester.pump();
      await waitFor(tester, _failedStart, 'the registered state');

      expect(await devicesOnDisk(tester), hasLength(1));
      expect(starts, isEmpty);
      expect(finished, isEmpty);
      final before = requests.length;

      // Still withdrawn: the retry is refused the same way and registers nothing.
      await tester.tap(_startAgain);
      await tester.pump();
      await waitFor(tester, _failedStart, 'the registered state again');
      expect(starts, isEmpty);

      library.level = LibraryAccess.limited;
      await tester.tap(_startAgain);
      await tester.pump();
      await settleOrFail(
        tester,
        done: () => finished.isNotEmpty,
        what: 'the flow to finish',
      );

      expect(finished, [BackupOnboardingOutcome.setUp]);
      expect(starts, hasLength(1));
      expect(await devicesOnDisk(tester), hasLength(1));
      expect(ids, 1, reason: 'registered once');
      expect(requests.length, before, reason: 'Files was not asked again');
    });

    testWidgets('the account changed: no run starts for it', (tester) async {
      await show(tester, compose(), until: _submit);
      duringRegistration(() => signedIn = null);

      await tester.tap(_submit);
      await tester.pump();
      await waitFor(tester, _failedStart, 'the registered state');

      expect(starts, isEmpty);
      expect(finished, isEmpty);
      expect(await devicesOnDisk(tester), hasLength(1));
    });

    testWidgets('a start that fails is retried with the same submission and '
        'no second registration', (tester) async {
      startFailure = StateError('no');
      await show(tester, compose(), until: _submit);

      await tester.tap(_submit);
      await tester.pump();
      await waitFor(tester, _failedStart, 'the registered state');
      expect(starts, hasLength(1));
      final before = requests.length;

      startFailure = null;
      await tester.tap(_startAgain);
      await tester.pump();
      await settleOrFail(
        tester,
        done: () => finished.isNotEmpty,
        what: 'the flow to finish',
      );

      expect(starts, hasLength(2));
      expect(starts.last, same(starts.first));
      expect(finished, [BackupOnboardingOutcome.setUp]);
      expect(ids, 1);
      expect(await devicesOnDisk(tester), hasLength(1));
      expect(requests.length, before, reason: 'Files was not asked again');
    });
  });
}
