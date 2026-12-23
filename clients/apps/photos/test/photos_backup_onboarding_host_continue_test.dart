// The onboarding host's first run for a confirmed Continue (mobile-apps 17.2): the host launches
// it through `FirstRunLauncher.launchContinue` with `BackupRunStart.prepareContinuingToComplete`
// bound to the exact submission and to the household pinned when the Continue was registered
// (never one asked for later), and with the live library access as its required last look.
// Real host, real registrar and run start, a real ledger file in a temporary folder and fake
// servers; nothing here touches a platform, a real server or real data.

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:drift/drift.dart'
    show ApplyInterceptor, QueryExecutor, QueryInterceptor, driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/backup/backup_access.dart';
import 'package:photos/backup/backup_access_request.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/backup_run_start.dart';
import 'package:photos/backup/existing_device_folders.dart';
import 'package:photos/backup/first_run_launcher.dart';
import 'package:photos/backup/foreground_run.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/staging_space.dart';
import 'package:photos/photos_backup_onboarding.dart';
import 'package:photos/photos_backup_onboarding_host.dart';
import 'package:photos/photos_backup_onboarding_library.dart';
import 'package:photos/photos_backup_onboarding_ports.dart';
import 'package:photos/photos_backup_setup_form.dart';
import 'package:stube_core/hashing.dart';
import 'package:stube_core/stube_core.dart';

import '../../../packages/stube_core/test/support/fake_upload_server.dart';
import 'backup/support/fake_files_server.dart';
import 'support/app_fixture.dart' show FakeSecrets;
import 'support/onboarding_library_fakes.dart'
    show HeldLocation, HeldRequester, HeldSettings;

final _origin = Uri.parse('https://home.example.test');
const _account = 'stube:identity:account:alex';
const _household = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008';
const _other = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60009';

Uint8List _bytes(String localId) => Uint8List.fromList([
  for (var i = 0; i < 12; i++)
    (localId.codeUnits.fold(i, (a, b) => a * 31 + b)) % 251,
]);

String _hashOf(String localId) =>
    (Blake3Hasher()..update(_bytes(localId))).finalizeHex();

LibraryAsset _asset(String id, LibraryKind kind, DateTime at) => LibraryAsset(
  localId: id,
  kind: kind,
  originalName: kind == LibraryKind.photo ? '$id.jpg' : '$id.mp4',
  modifiedAt: at,
  takenAt: at,
);

final class _Library implements LibrarySource {
  _Library(this.items);

  List<LibraryAsset> items;
  LibraryAccess level = LibraryAccess.full;
  var enumerations = 0;
  final opened = <String>[];

  @override
  Future<LibraryAccess> access() async => level;

  @override
  Stream<LibraryAsset> assets() async* {
    enumerations++;
    yield* Stream.fromIterable(items);
  }

  @override
  Stream<List<int>> open(String localId, String resource) {
    opened.add(localId);
    return Stream.value(_bytes(localId));
  }
}

final class _Space implements StagingSpaceBridge {
  @override
  Future<int> freeBytes(String path) async => 100 << 30;
}

final class _Closes extends QueryInterceptor {
  var closes = 0;

  @override
  Future<void> close(QueryExecutor inner) {
    closes++;
    return super.close(inner);
  }
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Directory dir;
  late Directory locks;
  late AccountDirectories directories;
  late Directory durable;
  late AccountScope scope;
  late AccountSession session;
  late FakeFilesServer files;
  late FakeUploadServer uploads;
  late List<http.BaseRequest> requests;
  late http.Client network;
  late _Library source;
  late PhotosBackupOnboardingHost host;
  late FakeNode annaFolder;
  final ledgers = <_Closes>[];
  var current = true;
  var sessionEnd = Completer<void>();
  AccountScope? signedIn;
  String? household;
  Completer<void>? holdPreparing;
  Completer<void>? preparing;
  late DateTime now;

  Future<AccountSession> sessionFor({String? bound = _household}) async {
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
        household: bound,
      ),
      server: Server(
        origin: _origin,
        info: ServerInfo(name: 'Home', version: '1', modules: const {}),
      ),
      tokens: manager,
    );
  }

  PhotosBackupOnboardingHost makeHost({bool offerContinue = true}) =>
      PhotosBackupOnboardingHost(
        session: session,
        directories: directories,
        library: PhotosBackupOnboardingLibrary(
          access: BackupAccessFlow(
            source: source,
            location: HeldLocation(),
            requester: HeldRequester(() {}),
          ),
          source: source,
          settings: HeldSettings(),
          currentScope: () => signedIn,
        ),
        source: source,
        conditions: () async => const DeviceConditions(
          network: NetworkState(link: NetworkLink.wifi),
        ),
        isCurrent: () => current,
        sessionEnded: sessionEnd.future,
        onAuthenticationFailure: (_) async {},
        httpClient: network,
        uploadClient: network,
        currentHousehold: () async => household,
        offerContinue: offerContinue,
        openLedger: (file, scope) async {
          final counting = _Closes();
          ledgers.add(counting);
          final ledger = await BackupLedger.open(
            NativeDatabase(file).interceptWith(counting),
            scope,
          );
          final hold = holdPreparing;
          if (hold != null) {
            holdPreparing = null;
            preparing!.complete();
            await hold.future;
          }
          return ledger;
        },
        stagingSpace: _Space(),
        sleep: (_) async {},
      );

  BackupContinueSubmission submission({
    LibraryAccess media = LibraryAccess.full,
    BackupPolicy policy = const BackupPolicy(),
    DateTime? since,
    ExistingDeviceFolder? folder,
    String name = 'Anna',
  }) => BackupContinueSubmission(
    scope: scope,
    folder: folder ?? ExistingDeviceFolder(id: annaFolder.id, name: 'Anna'),
    choice: BackupSetupChoice(deviceName: name, policy: policy, since: since),
    access: BackupAccess(media: media, location: true),
  );

  /// The flow's registration of the Continue, through the host's own port.
  Future<void> register(BackupContinueSubmission confirmed) =>
      host.ports.continuing!.prepareContinue(confirmed);

  File setupFile() => File('${durable.path}/backup-setup.json');
  Map<String, Object?> setupJson() =>
      jsonDecode(setupFile().readAsStringSync()) as Map<String, Object?>;
  void rewriteSetup(void Function(Map<String, Object?>) change) {
    final json = setupJson();
    change(json);
    setupFile().writeAsStringSync(jsonEncode(json));
  }

  Future<Object> failureOf(Future<void> Function() action) async {
    try {
      await action();
    } on Object catch (e) {
      return e;
    }
    fail('expected a refusal');
  }

  void expectLedgersClosedOnce() {
    for (final ledger in ledgers) {
      expect(ledger.closes, 1, reason: 'every opened ledger closed once');
    }
  }

  void expectNothingStarted() {
    expect(source.enumerations, 0, reason: 'the library was not read');
    expect(source.opened, isEmpty);
    expect(
      files.requests('POST', '/api/files/v1/files'),
      isEmpty,
      reason: 'no file was made',
    );
    expect(host.launcher.running, isFalse);
  }

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('host-continue');
    locks = Directory('${dir.path}/locks')..createSync();
    directories = AccountDirectories(Directory('${dir.path}/app'));
    durable = directories.durableFor(_origin, _account);
    scope = backupScopeFor(_origin, _account);
    session = await sessionFor();
    files = FakeFilesServer();
    uploads = FakeUploadServer();
    requests = [];
    network = MockClient.streaming((request, body) async {
      requests.add(request);
      final path = request.url.path;
      if (path == '/api/v1/me/households') {
        return http.StreamedResponse(
          Stream.value(
            utf8.encode(
              jsonEncode({
                'items': [
                  if (household != null)
                    {
                      'id': household,
                      'name': 'Home',
                      'role': 'member',
                      'current': true,
                    },
                ],
                'next_cursor': null,
              }),
            ),
          ),
          200,
          headers: {'content-type': 'application/json'},
        );
      }
      final target =
          path.startsWith('/api/files/') ||
              path == '/api/v1/shares' ||
              path == '/api/v1/share-links'
          ? files.client
          : uploads.client;
      return target.send(
        http.Request(request.method, request.url)
          ..headers.addAll(request.headers)
          ..bodyBytes = await body.toBytes(),
      );
    });
    now = DateTime.now();
    source = _Library([
      _asset('old', LibraryKind.photo, now.subtract(const Duration(days: 60))),
      _asset('new', LibraryKind.photo, now),
      _asset('clip', LibraryKind.video, now),
    ]);
    for (final id in ['old', 'new', 'clip']) {
      files.claimed.add(_hashOf(id));
    }
    final photos = files.addFolder('Photos', parent: files.root.id);
    annaFolder = files.addFolder('Anna', parent: photos.id);
    for (final id in ['old', 'new']) {
      files.addFile('Server $id.jpg', _hashOf(id), parent: annaFolder.id);
    }
    signedIn = scope;
    household = _household;
    current = true;
    sessionEnd = Completer<void>();
    holdPreparing = null;
    ledgers.clear();
    host = makeHost();
  });
  tearDown(() async {
    unawaited(host.close());
    await dir.delete(recursive: true);
  });

  group('a registered Continue', () {
    test('runs_bound_to_the_submission_and_the_pinned_household', () async {
      final confirmed = submission();
      await register(confirmed);
      requests.clear();

      await host.launchContinue(confirmed);
      await host.launcher.settled;

      final result = host.launcher.state.result as RunEnded;
      expect(
        (result.alreadyBackedUp, result.uploaded, result.stopReason),
        (2, 1, null),
      );
      expect([for (final n in files.filesIn(annaFolder.id)) n.name]..sort(), [
        'Server new.jpg',
        'Server old.jpg',
        'clip.mp4',
      ]);
      expect(files.requests('POST', '/api/files/v1/folders'), isEmpty);
      expect(
        setupJson()['state'],
        'complete',
        reason: 'a full success finishes the record',
      );
      expectLedgersClosedOnce();
    });

    test('the_run_is_the_one_the_person_confirmed_not_the_default', () async {
      final confirmed = submission(
        policy: const BackupPolicy(includeVideos: false),
        // A day, as the form gives it: the record keeps milliseconds.
        since: DateTime.fromMillisecondsSinceEpoch(now.millisecondsSinceEpoch)
            .subtract(const Duration(days: 1)),
      );
      await register(confirmed);

      await host.launchContinue(confirmed);
      await host.launcher.settled;

      expect(source.opened.toSet(), {
        'new',
      }, reason: 'no video, nothing before the start day');
      expectLedgersClosedOnce();
    });

    test('the_exact_ledger_is_not_opened_for_another_submission', () async {
      await register(submission());
      final changed = submission(
        policy: const BackupPolicy(includeVideos: false),
      );

      final refused = await failureOf(() => host.launchContinue(changed));

      expect(refused, isA<OnboardingContinueUnbound>());
      expect(ledgers, isEmpty);
      expectNothingStarted();
    });
  });

  group('no trustworthy binding', () {
    test('a_continue_never_registered_by_this_host_is_refused', () async {
      // The record exists on disk, written by an earlier registration, but nothing pinned the
      // household the person confirmed it in: the record's own word is not a confirmation.
      await BackupRegistrar(
        session: session,
        directories: directories,
        isCurrent: () => true,
        onAuthenticationFailure: (_) async {},
        httpClient: network,
        currentHousehold: () async => household,
      ).prepareContinue(
        BackupContinueRequest(
          scope: scope,
          folder: ExistingDeviceFolder(id: annaFolder.id, name: 'Anna'),
          policy: const BackupPolicy(),
          since: null,
          access: const BackupAccess(media: LibraryAccess.full, location: true),
        ),
      );
      requests.clear();
      final before = setupFile().readAsStringSync();

      final refused = await failureOf(() => host.launchContinue(submission()));

      expect(refused, isA<OnboardingContinueUnbound>());
      expect(ledgers, isEmpty);
      expect(requests, isEmpty);
      expectNothingStarted();
      expect(setupFile().readAsStringSync(), before);
    });

    test(
      'a_host_that_does_not_offer_continue_refuses_and_shows_nothing',
      () async {
        final plain = makeHost(offerContinue: false);
        addTearDown(plain.close);

        expect(plain.ports.continuing, isNull, reason: 'the flow is unchanged');
        final refused = await failureOf(
          () => plain.launchContinue(submission()),
        );
        expect(refused, isA<OnboardingContinueUnbound>());
        expect(requests, isEmpty);
      },
    );

    test(
      'the_household_is_not_taken_from_the_server_after_the_choice',
      () async {
        final confirmed = submission();
        await register(confirmed);
        // The record is replaced by one of another household and the server names that one now:
        // a household inferred from a later lookup would accept it.
        rewriteSetup((m) => m['household'] = _other);
        household = _other;
        requests.clear();

        final refused = await failureOf(() => host.launchContinue(confirmed));

        expect(
          (refused as BackupRunRefused).refusal,
          BackupRunRefusal.continueBindingMismatch,
        );
        expect(
          requests,
          isEmpty,
          reason: 'before the household was even asked',
        );
        expectNothingStarted();
        expectLedgersClosedOnce();
      },
    );
  });

  group('what changed since the choice', () {
    final changes = <String, void Function(Map<String, Object?>)>{
      'the folder name': (m) {
        m['continueFolderName'] = 'Bo';
        m['deviceName'] = 'Bo';
      },
      'the folder id': (m) => m['continueFolderId'] =
          'stube:files:folder:00000000-0000-4000-8000-0000000000aa',
      'a policy flag': (m) => (m['policy'] as Map)['includeVideos'] = false,
      'the start day': (m) => m['since'] = 1,
    };
    for (final entry in changes.entries) {
      test('${entry.key} in the record is refused', () async {
        final confirmed = submission();
        await register(confirmed);
        rewriteSetup(entry.value);

        final refused = await failureOf(() => host.launchContinue(confirmed));

        expect(
          (refused as BackupRunRefused).refusal,
          BackupRunRefusal.continueBindingMismatch,
        );
        expectNothingStarted();
        expectLedgersClosedOnce();
      });
    }

    test('a_household_switch_after_the_choice_refuses_the_run', () async {
      final confirmed = submission();
      await register(confirmed);
      household = _other;

      final refused = await failureOf(() => host.launchContinue(confirmed));

      expect(
        (refused as BackupRunRefused).refusal,
        BackupRunRefusal.householdChanged,
      );
      expectNothingStarted();
      expectLedgersClosedOnce();
    });

    test('an_account_that_is_no_longer_signed_in_is_refused', () async {
      final confirmed = submission();
      await register(confirmed);
      signedIn = null;

      final refused = await failureOf(() => host.launchContinue(confirmed));

      expect(refused, isA<OnboardingSessionChanged>());
      expectNothingStarted();
      expectLedgersClosedOnce();
    });
  });

  group('the library access is looked at again', () {
    test('limited_that_became_everything_refuses_and_starts_nothing', () async {
      source.level = LibraryAccess.limited;
      final confirmed = submission(media: LibraryAccess.limited);
      await register(confirmed);
      source.level = LibraryAccess.full;

      final refused = await failureOf(() => host.launchContinue(confirmed));

      expect(refused, isA<OnboardingAccessBroadened>());
      expectNothingStarted();
      expectLedgersClosedOnce();
      expect(setupJson()['state'], 'pending');

      // The person confirms again under the new access, which pins the grant they saw.
      final again = submission();
      await register(again);
      await host.launchContinue(again);
      await host.launcher.settled;
      expect(host.launcher.state.phase, FirstRunPhase.ended);
      expectLedgersClosedOnce();
    });

    test('a_copy_claiming_everything_cannot_reuse_a_limited_pin', () async {
      source.level = LibraryAccess.limited;
      await register(submission(media: LibraryAccess.limited));
      source.level = LibraryAccess.full;
      requests.clear();

      // Identical folder, policy and start day, but it says everything was confirmed.
      final copy = submission(media: LibraryAccess.full);
      final refused = await failureOf(() => host.launchContinue(copy));

      expect(refused, isA<OnboardingContinueUnbound>());
      expect(ledgers, isEmpty);
      expect(requests, isEmpty);
      expectNothingStarted();
      expect(setupJson()['state'], 'pending');
    });

    test(
      'the_original_limited_submission_is_still_judged_on_its_own',
      () async {
        source.level = LibraryAccess.limited;
        final original = submission(media: LibraryAccess.limited);
        await register(original);
        source.level = LibraryAccess.full;

        final refused = await failureOf(() => host.launchContinue(original));

        expect(refused, isA<OnboardingAccessBroadened>());
        expectNothingStarted();
        expectLedgersClosedOnce();
      },
    );

    test('a_fresh_confirmation_under_everything_pins_and_starts', () async {
      source.level = LibraryAccess.limited;
      await register(submission(media: LibraryAccess.limited));
      source.level = LibraryAccess.full;
      final fresh = submission(media: LibraryAccess.full);

      await register(fresh);
      await host.launchContinue(fresh);
      await host.launcher.settled;

      expect(host.launcher.state.phase, FirstRunPhase.ended);
      expectLedgersClosedOnce();
    });

    group('only the latest confirmation of the setup holds the pin', () {
      // Full, then confirmed again under limited, then the library is full again.
      Future<(BackupContinueSubmission, BackupContinueSubmission)>
      fullThenLimitedThenFull() async {
        final first = submission(media: LibraryAccess.full);
        await register(first);
        source.level = LibraryAccess.limited;
        final latest = submission(media: LibraryAccess.limited);
        await register(latest);
        source.level = LibraryAccess.full;
        requests.clear();
        return (first, latest);
      }

      test('the_earlier_full_submission_no_longer_authorizes', () async {
        final (first, _) = await fullThenLimitedThenFull();

        final refused = await failureOf(() => host.launchContinue(first));

        expect(refused, isA<OnboardingContinueUnbound>());
        expect(ledgers, isEmpty);
        expect(requests, isEmpty);
        expectNothingStarted();
        expect(setupJson()['state'], 'pending');
      });

      test('a_copy_claiming_full_is_no_better', () async {
        await fullThenLimitedThenFull();

        final refused = await failureOf(
          () => host.launchContinue(submission(media: LibraryAccess.full)),
        );

        expect(refused, isA<OnboardingContinueUnbound>());
        expect(ledgers, isEmpty);
        expectNothingStarted();
      });

      test('the_latest_limited_submission_is_judged_on_its_own', () async {
        final (_, latest) = await fullThenLimitedThenFull();

        final refused = await failureOf(() => host.launchContinue(latest));

        expect(refused, isA<OnboardingAccessBroadened>());
        expectNothingStarted();
        expectLedgersClosedOnce();
        expect(setupJson()['state'], 'pending');
      });

      test('a_fresh_full_confirmation_launches', () async {
        await fullThenLimitedThenFull();
        final fresh = submission(media: LibraryAccess.full);

        await register(fresh);
        await host.launchContinue(fresh);
        await host.launcher.settled;

        expect(host.launcher.state.phase, FirstRunPhase.ended);
        expectLedgersClosedOnce();
      });
    });

    test('access_that_was_withdrawn_refuses', () async {
      final confirmed = submission();
      await register(confirmed);
      source.level = LibraryAccess.denied;

      final refused = await failureOf(() => host.launchContinue(confirmed));

      expect(refused, isA<OnboardingAccessLost>());
      expectNothingStarted();
      expectLedgersClosedOnce();
    });

    test('access_that_narrowed_still_starts', () async {
      final confirmed = submission();
      await register(confirmed);
      source.level = LibraryAccess.limited;

      await host.launchContinue(confirmed);
      await host.launcher.settled;

      expect(host.launcher.state.phase, FirstRunPhase.ended);
      expectLedgersClosedOnce();
    });
  });

  group('the flow\'s own start through the ports', () {
    Future<void> Function(BackupContinueSubmission) start() =>
        host.ports.continuing!.startContinue!;

    test('a_host_that_offers_continue_gives_the_flow_the_launch', () async {
      expect(host.ports.continuing!.startContinue, isNotNull);
      final plain = makeHost(offerContinue: false);
      addTearDown(plain.close);
      expect(plain.ports.continuing, isNull);
    });

    test(
      'the_flow_launches_what_it_bound_and_the_run_is_the_ordinary_one',
      () async {
        final confirmed = submission();
        await register(confirmed);
        requests.clear();

        await start()(confirmed);
        await host.launcher.settled;

        final result = host.launcher.state.result as RunEnded;
        expect(
          (result.alreadyBackedUp, result.uploaded, result.stopReason),
          (2, 1, null),
        );
        expect(setupJson()['state'], 'complete');
        expectLedgersClosedOnce();
      },
    );

    test('a_launch_the_flow_did_not_bind_is_refused_unbound', () async {
      await register(submission());
      requests.clear();

      final refused = await failureOf(
        () => start()(submission(media: LibraryAccess.limited)),
      );

      expect(refused, isA<OnboardingContinueUnbound>());
      expect(ledgers, isEmpty);
      expect(requests, isEmpty);
      expectNothingStarted();
    });

    test('grown_access_is_reported_to_the_flow_and_only_a_new_confirmation_launches', () async {
      source.level = LibraryAccess.limited;
      final limited = submission(media: LibraryAccess.limited);
      await register(limited);
      source.level = LibraryAccess.full;

      final refused = await failureOf(() => start()(limited));

      expect(
        (refused as OnboardingAccessBroadened).access.media,
        LibraryAccess.full,
      );
      expectNothingStarted();
      expect(setupJson()['state'], 'pending');

      // The flow shows the form again; its explicit confirmation binds under full and launches
      // that submission, with the policy and start day kept.
      final again = submission();
      await register(again);
      await start()(again);
      await host.launcher.settled;
      expect(host.launcher.state.phase, FirstRunPhase.ended);
      expectLedgersClosedOnce();
    });

    test('a_refused_launch_can_be_tried_again_without_binding_again', () async {
      final confirmed = submission();
      await register(confirmed);
      signedIn = null;
      final refused = await failureOf(() => start()(confirmed));
      expect(refused, isA<OnboardingSessionChanged>());
      expectNothingStarted();

      signedIn = scope;
      await start()(confirmed);
      await host.launcher.settled;
      expect(host.launcher.state.phase, FirstRunPhase.ended);
    });
  });

  group('the host closing and the session ending', () {
    test(
      'closing_while_preparing_refuses_and_closes_the_ledger_once',
      () async {
        final confirmed = submission();
        await register(confirmed);
        holdPreparing = Completer<void>();
        preparing = Completer<void>();
        final release = holdPreparing!;

        final launching = failureOf(() => host.launchContinue(confirmed));
        await preparing!.future;
        final closing = host.close();
        release.complete();
        final refused = await launching;
        await closing;

        expect(refused, isA<FirstRunRefused>());
        expectNothingStarted();
        expectLedgersClosedOnce();
      },
    );

    test('the_session_ending_while_preparing_refuses', () async {
      final confirmed = submission();
      await register(confirmed);
      holdPreparing = Completer<void>();
      preparing = Completer<void>();
      final release = holdPreparing!;

      final launching = failureOf(() => host.launchContinue(confirmed));
      await preparing!.future;
      current = false;
      sessionEnd.complete();
      release.complete();
      final refused = await launching;

      expect(refused, anyOf(isA<FirstRunRefused>(), isA<BackupRunRefused>()));
      expectNothingStarted();
      expectLedgersClosedOnce();
    });

    test('a_closed_host_launches_nothing', () async {
      final confirmed = submission();
      await register(confirmed);
      await host.close();
      requests.clear();

      final refused = await failureOf(() => host.launchContinue(confirmed));

      expect(refused, isA<FirstRunRefused>());
      expect(requests, isEmpty);
      expectNothingStarted();
    });
  });

  group('ordinary launches', () {
    test('the_ordinary_launcher_still_refuses_a_pending_continue', () async {
      final confirmed = submission();
      await register(confirmed);

      final refused = await failureOf(
        () => host.launcher.launch(
          BackupOnboardingSubmission(
            scope: scope,
            choice: confirmed.choice,
            access: confirmed.access,
          ),
        ),
      );

      expect(
        (refused as BackupRunRefused).refusal,
        BackupRunRefusal.setupUnfinished,
      );
      expectNothingStarted();
      expectLedgersClosedOnce();
    });
  });
}
