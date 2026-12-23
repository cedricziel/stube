// The onboarding flow on the ports Photos composes (mobile-apps 17.1): the real library adapters
// over a synthetic library, the real registrar over a real ledger file in a temporary folder and
// the Files fake, and a start the test holds. No platform, no prompt, no photo bytes, no network
// beyond the fake. The flow is the real widget; the account, the access and the session change
// under it exactly where each test says.

import 'dart:async';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/backup_access.dart';
import 'package:photos/backup/backup_access_request.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/existing_device_folders.dart';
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
final _widened = find.textContaining('changed while you were setting up');
final _widenedStart = find.textContaining('changed before its first backup');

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
  late List<BackupContinueSubmission> continueStarts;
  Object? continueStartFailure;
  var ids = 0;
  var tokens = 0;

  Future<AccountSession> sessionFor({String token = 'active-token'}) async {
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
        accessToken: token,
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

  BackupRegistrar registrar({AccountSession? as, bool Function()? alive}) =>
      BackupRegistrar(
        session: as ?? session,
        directories: directories,
        isCurrent: alive ?? () => true,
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
    Object? continueSession,
    bool launchContinue = false,
  }) => composeBackupOnboardingPorts(
    continueSession: continueSession,
    startContinue: !launchContinue
        ? null
        : (submission) async {
            continueStarts.add(submission);
            if (continueStartFailure case final failure?) throw failure;
          },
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

  /// The devices of the ledger, none when no ledger was made.
  Future<List<DeviceRow>> devicesIfAny(WidgetTester tester) async =>
      File('${durable.path}/$backupLedgerFileName').existsSync()
      ? devicesOnDisk(tester)
      : <DeviceRow>[];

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
    continueStarts = [];
    continueStartFailure = null;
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

    testWidgets('selected items became everything: nothing is registered until '
        'the person confirms the form again', (tester) async {
      library.level = LibraryAccess.limited;
      await show(tester, compose(), until: _submit);
      await tester.enterText(_name, 'Kitchen tablet');
      final counted = library.enumerations;

      library.level = LibraryAccess.full; // widened before the press
      await tester.tap(_submit);
      await tester.pump();
      await waitFor(tester, _widened, 'the notice');

      expect(find.textContaining('all photos and videos'), findsOneWidget);
      expect(requests, isEmpty);
      expect(nothingOnDisk(), isTrue);
      expect(starts, isEmpty);
      expect(finished, isEmpty);
      expect(requester.requests, 0);
      expect(
        tester.widget<TextField>(_name).controller!.text,
        'Android device',
        reason: 'a fresh form, not the one confirmed under less',
      );
      await settleOrFail(
        tester,
        done: () => library.enumerations > counted,
        what: 'the count of the new form',
      );

      await tester.tap(_submit);
      await tester.pump();
      await settleOrFail(
        tester,
        done: () => finished.isNotEmpty,
        what: 'the flow to finish',
      );

      expect(finished, [BackupOnboardingOutcome.setUp]);
      expect(starts.single.access.media, LibraryAccess.full);
      expect(ids, 1);
      expect(await devicesOnDisk(tester), hasLength(1));
    });

    testWidgets('everything became selected items: it carries on, with what '
        'is allowed now', (tester) async {
      await show(tester, compose(), until: _submit);

      library.level = LibraryAccess.limited;
      await tester.tap(_submit);
      await tester.pump();
      await settleOrFail(
        tester,
        done: () => finished.isNotEmpty,
        what: 'the flow to finish',
      );

      expect(finished, [BackupOnboardingOutcome.setUp]);
      expect(starts.single.access.media, LibraryAccess.limited);
      expect(starts.single.access.selectedOnly, isTrue);
      expect(await devicesOnDisk(tester), hasLength(1));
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

    testWidgets(
      'selected items became everything: the device stays registered, '
      'no run starts until the person starts it knowing',
      (tester) async {
        library.level = LibraryAccess.limited;
        await show(tester, compose(), until: _submit);
        duringRegistration(() => library.level = LibraryAccess.full);

        await tester.tap(_submit);
        await tester.pump();
        await waitFor(tester, _widenedStart, 'the registered state');

        expect(find.textContaining('all photos and videos'), findsOneWidget);
        expect(await devicesOnDisk(tester), hasLength(1));
        expect(starts, isEmpty);
        expect(finished, isEmpty);
        final before = requests.length;

        await tester.tap(_startAgain);
        await tester.pump();
        await settleOrFail(
          tester,
          done: () => finished.isNotEmpty,
          what: 'the flow to finish',
        );

        expect(finished, [BackupOnboardingOutcome.setUp]);
        expect(starts.single.access.media, LibraryAccess.full);
        expect(ids, 1, reason: 'registered once');
        expect(requests.length, before, reason: 'Files was not asked again');
        expect(await devicesOnDisk(tester), hasLength(1));
      },
    );

    testWidgets('everything became selected items: the run starts with what '
        'is allowed now', (tester) async {
      await show(tester, compose(), until: _submit);
      duringRegistration(() => library.level = LibraryAccess.limited);

      await tester.tap(_submit);
      await tester.pump();
      await settleOrFail(
        tester,
        done: () => finished.isNotEmpty,
        what: 'the flow to finish',
      );

      expect(finished, [BackupOnboardingOutcome.setUp]);
      expect(starts.single.access.media, LibraryAccess.limited);
      expect(ids, 1);
    });

    testWidgets('the location permission lost meanwhile reaches the start, '
        'never the one shown before', (tester) async {
      await show(tester, compose(), until: _submit);
      duringRegistration(() => location.held = false);

      await tester.tap(_submit);
      await tester.pump();
      await settleOrFail(
        tester,
        done: () => finished.isNotEmpty,
        what: 'the flow to finish',
      );

      expect(starts.single.access.media, LibraryAccess.full);
      expect(starts.single.access.location, isFalse);
    });

    testWidgets('the location permission gained meanwhile reaches the start '
        'too: photos then go as taken, which is what was asked for', (
      tester,
    ) async {
      location.held = false;
      await show(tester, compose(), until: _submit);
      duringRegistration(() => location.held = true);

      await tester.tap(_submit);
      await tester.pump();
      await settleOrFail(
        tester,
        done: () => finished.isNotEmpty,
        what: 'the flow to finish',
      );

      expect(starts.single.access.location, isTrue);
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

    testWidgets('a start that fails is retried with what was confirmed and '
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
      expect(starts.last.choice, same(starts.first.choice));
      expect(starts.last.access.media, starts.first.access.media);
      expect(finished, [BackupOnboardingOutcome.setUp]);
      expect(ids, 1);
      expect(await devicesOnDisk(tester), hasLength(1));
      expect(requests.length, before, reason: 'Files was not asked again');
    });
  });

  group('continuing an earlier backup', () {
    final asNew = find.byKey(const ValueKey('photos-existing-folder-new'));
    final gone = find.textContaining('That folder changed');

    FakeNode earlier([String name = "Anna's iPhone"]) => files.addFolder(
      name,
      parent:
          (files.folderAt('Photos') ??
                  files.addFolder('Photos', parent: files.root.id))
              .id,
    );
    Finder pick(FakeNode folder) =>
        find.byKey(ValueKey('photos-existing-folder-continue-${folder.id}'));
    Future<void> showChoice(WidgetTester tester, FakeNode folder) =>
        show(tester, compose(continueSession: session), until: pick(folder));
    Future<void> continueIt(WidgetTester tester, FakeNode folder) async {
      await tester.tap(pick(folder));
      await tester.pump();
      await waitFor(tester, _submit, 'the form');
      await tester.tap(_submit);
      await tester.pump();
    }

    bool wroteToFiles() => requests.any((r) => r.method != 'GET');

    group('launching it', () {
      testWidgets('a bound Continue is launched with the exact confirmed '
          'submission and the flow leaves as started', (tester) async {
        final anna = earlier();
        await show(
          tester,
          compose(continueSession: session, launchContinue: true),
          until: pick(anna),
        );
        await continueIt(tester, anna);
        await settleOrFail(
          tester,
          done: () => finished.isNotEmpty,
          what: 'the flow to finish',
        );

        expect(finished, [BackupOnboardingOutcome.continueStarted]);
        final started = continueStarts.single;
        expect(started.scope, scope);
        expect(started.folder.id, anna.id);
        expect(started.choice.deviceName, "Anna's iPhone");
        expect(starts, isEmpty, reason: 'not the new-device start');
        final setup = (await tester.runAsync(
          () => readBackupSetup(durable, scope),
        ))!;
        expect(
          setup.state,
          BackupSetupState.pending,
          reason: 'the launch finishes the record, not the flow',
        );
      });

      testWidgets('a Continue that failed to bind launches nothing', (
        tester,
      ) async {
        final anna = earlier();
        await show(
          tester,
          compose(continueSession: session, launchContinue: true),
          until: pick(anna),
        );
        await tester.tap(pick(anna));
        await tester.pump();
        await waitFor(tester, _submit, 'the form');
        library.level = LibraryAccess.denied;
        await tester.tap(_submit);
        await tester.pump();
        await waitFor(tester, _failedSetUp, 'the failed submit');

        expect(continueStarts, isEmpty);
        expect(finished, isEmpty);
      });

      testWidgets('a failed launch is retried without binding again', (
        tester,
      ) async {
        final anna = earlier();
        continueStartFailure = StateError('later');
        await show(
          tester,
          compose(continueSession: session, launchContinue: true),
          until: pick(anna),
        );
        await continueIt(tester, anna);
        await waitFor(
          tester,
          find.textContaining('its backup did not start'),
          'the failed launch',
        );
        final writes = requests.where((r) => r.method != 'GET').length;
        expect(await devicesOnDisk(tester), hasLength(1));

        continueStartFailure = null;
        await tester.tap(_startAgain);
        await tester.pump();
        await settleOrFail(
          tester,
          done: () => finished.isNotEmpty,
          what: 'the flow to finish',
        );

        expect(finished, [BackupOnboardingOutcome.continueStarted]);
        expect(continueStarts, hasLength(2));
        expect(
          continueStarts.last.folder.id,
          continueStarts.first.folder.id,
          reason: 'the same Continue',
        );
        expect(
          requests.where((r) => r.method != 'GET').length,
          writes,
          reason: 'bound once: nothing written by the retry',
        );
        expect(await devicesOnDisk(tester), hasLength(1));
      });

      test('a start without a session offers no Continue at all', () {
        expect(compose(launchContinue: true).continuing, isNull);
      });
    });

    test('building the ports touches nothing', () {
      compose(continueSession: session);

      expect(requests, isEmpty);
      expect(nothingOnDisk(), isTrue);
    });

    testWidgets('without a session there is no choice at all', (tester) async {
      earlier();
      await show(tester, compose(), until: _submit);

      expect(asNew, findsNothing);
      expect(requests, isEmpty, reason: 'no folders were looked up');
    });

    testWidgets('looking only reads, then Continue binds the chosen folder, '
        'pending, and starts nothing', (tester) async {
      final anna = earlier();
      await showChoice(tester, anna);
      expect(requests.every((r) => r.method == 'GET'), isTrue);
      expect(nothingOnDisk(), isTrue, reason: 'nothing bound by looking');

      await continueIt(tester, anna);
      await settleOrFail(
        tester,
        done: () => finished.isNotEmpty,
        what: 'the flow to finish',
      );

      expect(finished, [BackupOnboardingOutcome.continuePending]);
      expect(starts, isEmpty, reason: 'no ordinary backup');
      final device = (await devicesOnDisk(tester)).single;
      expect(device.rootFolderId, anna.id);
      expect(device.name, "Anna's iPhone");
      final setup = (await tester.runAsync(
        () => readBackupSetup(durable, scope),
      ))!;
      expect(setup.state, BackupSetupState.pending);
      expect(setup.continueFolder!.id, anna.id);
      expect(wroteToFiles(), isFalse, reason: 'nothing created or renamed');
    });

    testWidgets('"new" registers a device and never adopts a candidate, '
        'even one of its own name', (tester) async {
      final taken = earlier('Android device');
      await showChoice(tester, taken);
      await tester.tap(asNew);
      await tester.pump();
      await waitFor(tester, _submit, 'the form');
      final name = find.byKey(const ValueKey('photos-backup-setup-name'));
      expect(
        tester.widget<TextField>(name).controller!.text,
        'Android device 2',
      );
      // Typed back to the taken name all the same.
      await tester.enterText(name, 'Android device');
      await tester.pump();
      await tester.tap(_submit);
      await tester.pump();
      await waitFor(
        tester,
        find.textContaining('is already on your server'),
        'the failed submit',
      );

      expect(finished, isEmpty);
      expect(starts, isEmpty);
      expect(
        (await devicesOnDisk(tester)).single.rootFolderId,
        isNull,
        reason: 'the folder of that name was not adopted',
      );
      expect(files.folderAt('Photos/Android device')!.id, taken.id);
    });

    testWidgets('"new" with another name registers as before', (tester) async {
      final anna = earlier();
      await showChoice(tester, anna);
      await tester.tap(asNew);
      await tester.pump();
      await waitFor(tester, _submit, 'the form');
      await tester.tap(_submit);
      await tester.pump();
      await settleOrFail(
        tester,
        done: () => finished.isNotEmpty,
        what: 'the flow to finish',
      );

      expect(finished, [BackupOnboardingOutcome.setUp]);
      expect(files.folderAt('Photos/Android device'), isNotNull);
      expect((await devicesOnDisk(tester)).single.rootFolderId, isNot(anna.id));
    });

    testWidgets('skipping from the choice leaves nothing', (tester) async {
      final anna = earlier();
      await showChoice(tester, anna);
      await tester.tap(
        find.byKey(const ValueKey('photos-existing-folder-skip')),
      );
      await tester.pump();

      expect(finished, [BackupOnboardingOutcome.skipped]);
      expect(nothingOnDisk(), isTrue);
      expect(wroteToFiles(), isFalse);
    });

    testWidgets('access withdrawn on submit binds nothing, and a retry '
        'continues the same folder', (tester) async {
      final anna = earlier();
      await showChoice(tester, anna);
      await tester.tap(pick(anna));
      await tester.pump();
      await waitFor(tester, _submit, 'the form');

      library.level = LibraryAccess.denied;
      await tester.tap(_submit);
      await tester.pump();
      await waitFor(tester, _failedSetUp, 'the failed submit');
      expect(nothingOnDisk(), isTrue);
      expect(finished, isEmpty);

      library.level = LibraryAccess.full;
      await tester.tap(_submit);
      await tester.pump();
      await settleOrFail(
        tester,
        done: () => finished.isNotEmpty,
        what: 'the flow to finish',
      );
      expect((await devicesOnDisk(tester)).single.rootFolderId, anna.id);
      expect(starts, isEmpty);
    });

    testWidgets('selected items that became everything bind nothing until '
        'the person confirms again, for the same folder', (tester) async {
      library.level = LibraryAccess.limited;
      final anna = earlier();
      await showChoice(tester, anna);
      await tester.tap(pick(anna));
      await tester.pump();
      await waitFor(tester, _submit, 'the form');

      library.level = LibraryAccess.full;
      await tester.tap(_submit);
      await tester.pump();
      await waitFor(tester, _widened, 'the notice');

      expect(nothingOnDisk(), isTrue);
      expect(find.text("Photos/Anna's iPhone"), findsOneWidget);
      await tester.tap(_submit);
      await tester.pump();
      await settleOrFail(
        tester,
        done: () => finished.isNotEmpty,
        what: 'the flow to finish',
      );
      expect((await devicesOnDisk(tester)).single.rootFolderId, anna.id);
    });

    testWidgets('a folder that was deleted goes back to the choice: nothing '
        'bound, nothing made, no other target', (tester) async {
      final anna = earlier();
      final pixel = earlier('Pixel 6');
      await showChoice(tester, anna);
      files.delete(anna);

      await continueIt(tester, anna);
      await waitFor(tester, gone, 'the notice');
      await waitFor(tester, pick(pixel), 'the choice, again');

      expect(finished, isEmpty);
      expect(pick(anna), findsNothing);
      expect(wroteToFiles(), isFalse);
      expect(starts, isEmpty);
      expect(await devicesIfAny(tester), isEmpty);
    });

    testWidgets('a folder lost after the setup was saved is a retry of that '
        'folder, truthfully, never "nothing was set up"', (tester) async {
      final anna = earlier();
      await showChoice(tester, anna);
      await tester.tap(pick(anna));
      await tester.pump();
      await waitFor(tester, _submit, 'the form');
      await tester.runAsync(
        () => registrar().prepareContinue(
          BackupContinueRequest(
            scope: scope,
            folder: ExistingDeviceFolder(id: anna.id, name: anna.name),
            policy: const BackupPolicy(),
            since: null,
            access: const BackupAccess(
              media: LibraryAccess.full,
              location: true,
            ),
          ),
        ),
      );
      anna.live = false;

      await tester.tap(_submit);
      await tester.pump();
      await waitFor(
        tester,
        find.textContaining('setup is saved'),
        'the notice',
      );

      expect(gone, findsNothing);
      expect(find.textContaining('nothing was set up'), findsNothing);
      expect(
        find.byKey(const ValueKey('photos-backup-setup-back')),
        findsNothing,
      );
      expect(finished, isEmpty);
      expect((await devicesOnDisk(tester)).single.rootFolderId, anna.id);

      anna.live = true; // it is back; the same folder is continued
      await tester.tap(_submit);
      await tester.pump();
      await settleOrFail(
        tester,
        done: () => finished.isNotEmpty,
        what: 'the flow to finish',
      );
      expect(finished, [BackupOnboardingOutcome.continuePending]);
      expect(starts, isEmpty);
    });

    testWidgets('a folder shared meanwhile goes back to the choice', (
      tester,
    ) async {
      final anna = earlier();
      await showChoice(tester, anna);
      files.grants.add(anna.id);

      await continueIt(tester, anna);
      await waitFor(tester, gone, 'the notice');

      expect(starts, isEmpty);
      expect(await devicesIfAny(tester), isEmpty);
    });

    testWidgets('a folder renamed meanwhile is not continued by its old name', (
      tester,
    ) async {
      final anna = earlier();
      await showChoice(tester, anna);
      anna.name = 'Renamed';

      await continueIt(tester, anna);
      await waitFor(tester, gone, 'the notice');

      expect(await devicesIfAny(tester), isEmpty);
      expect(wroteToFiles(), isFalse);
    });

    testWidgets('Files out of reach is a retry of the same folder, not a '
        'switch', (tester) async {
      final anna = earlier();
      await showChoice(tester, anna);
      await tester.tap(pick(anna));
      await tester.pump();
      await waitFor(tester, _submit, 'the form');
      files.intercept = (r) => r.path.endsWith('/path')
          ? files.refuse(503, 'urn:stube:problem:unavailable')
          : null;

      await tester.tap(_submit);
      await tester.pump();
      await waitFor(tester, _failedSetUp, 'the failed submit');
      expect(gone, findsNothing);
      expect(nothingOnDisk(), isFalse);
      expect(await devicesIfAny(tester), isEmpty);

      files.intercept = null;
      await tester.tap(_submit);
      await tester.pump();
      await settleOrFail(
        tester,
        done: () => finished.isNotEmpty,
        what: 'the flow to finish',
      );
      expect(finished, [BackupOnboardingOutcome.continuePending]);
      expect((await devicesOnDisk(tester)).single.rootFolderId, anna.id);
    });

    testWidgets('no registrar for the account: nothing is bound and the '
        'folders are not looked up', (tester) async {
      earlier();
      await show(
        tester,
        compose(continueSession: session, registrarFor: (_) => null),
        until: find.byKey(const ValueKey('photos-existing-folder-retry')),
      );

      expect(requests, isEmpty);
      expect(asNew, findsOneWidget, reason: 'new stays the person\'s choice');
      expect(nothingOnDisk(), isTrue);
    });

    testWidgets('the session ending at the submit is a failure of the same '
        'folder, never gone', (tester) async {
      final anna = earlier();
      var alive = true;
      await show(
        tester,
        compose(
          continueSession: session,
          registrarFor: (s) => s == scope && alive ? registrar() : null,
        ),
        until: pick(anna),
      );
      await tester.tap(pick(anna));
      await tester.pump();
      await waitFor(tester, _submit, 'the form');
      alive = false;

      await tester.tap(_submit);
      await tester.pump();
      await waitFor(tester, _failedSetUp, 'the failed submit');

      expect(gone, findsNothing);
      expect(nothingOnDisk(), isTrue);
      expect(starts, isEmpty);
    });

    group('a session replaced under an operation in flight', () {
      // The account is the same, the session is another: the operation that began under the old
      // one must end under it, never borrow the new one's credentials.
      late AccountSession replacement;
      var generation = 0;

      BackupRegistrar? live(AccountScope s) {
        if (s != scope) return null;
        return generation == 0
            ? registrar(alive: () => generation == 0)
            : registrar(as: replacement, alive: () => generation == 1);
      }

      setUp(() async {
        generation = 0;
        replacement = await sessionFor(token: 'replacement-token');
      });

      testWidgets('a Continue waiting for the access is not completed by the '
          'replacement', (tester) async {
        final anna = earlier();
        await show(
          tester,
          compose(continueSession: session, registrarFor: live),
          until: pick(anna),
        );
        await tester.tap(pick(anna));
        await tester.pump();
        await waitFor(tester, _submit, 'the form');
        final before = requests.length;

        library.accessGate = Completer<void>();
        await tester.tap(_submit);
        await tester.pump();
        generation = 1; // the session is replaced while the access is read
        library.accessGate!.complete();
        await tester.pump();
        await waitFor(tester, _failedSetUp, 'the failed submit');

        expect(requests.length, before, reason: 'no request under any session');
        expect(
          requests.where(
            (r) => r.headers['authorization'] == 'Bearer replacement-token',
          ),
          isEmpty,
        );
        expect(nothingOnDisk(), isTrue, reason: 'nothing was written');
        expect(finished, isEmpty);
        expect(starts, isEmpty);
      });

      testWidgets('folders being looked up under a replaced session are not '
          'offered', (tester) async {
        final anna = earlier();
        final reached = Completer<void>();
        final release = Completer<void>();
        files.before = (r) async {
          if (!reached.isCompleted) {
            reached.complete();
            await release.future;
          }
        };
        tall(tester);
        await tester.pumpWidget(
          MaterialApp(
            theme: StubeTheme.light(),
            home: Scaffold(
              body: PhotosBackupOnboarding(
                scope: scope,
                ports: compose(continueSession: session, registrarFor: live),
                onFinished: finished.add,
              ),
            ),
          ),
        );
        await settleOrFail(
          tester,
          done: () => reached.isCompleted,
          what: 'the folders request',
        );
        generation = 1;
        release.complete();
        await waitFor(
          tester,
          find.byKey(const ValueKey('photos-existing-folder-retry')),
          'the unknown answer',
        );

        expect(pick(anna), findsNothing, reason: 'nothing of the old session');
        expect(nothingOnDisk(), isTrue);
      });
    });
  });
}
