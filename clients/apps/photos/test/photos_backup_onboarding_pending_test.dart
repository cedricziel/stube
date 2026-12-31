// A pending Continue found when the onboarding flow opens after a restart (mobile-apps 17.2): the
// real saved record (written by the real registration) is shown to be confirmed again, then the
// library access is read fresh, the person consents to the exact saved folder, policy and start
// day, and only then the existing prepare and start ports run, once. The record, the session and
// the household are looked at again before that. Every service is a fake; nothing is registered,
// read or uploaded. Leaving keeps it pending, and a saved setup that cannot be trusted never
// becomes a new device.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/existing_device_folders.dart';
import 'package:photos/backup/library_source.dart' show LibraryAccess;
import 'package:photos/backup/pending_continue.dart';
import 'package:photos/photos_backup_onboarding.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/support/pending_continue_fixture.dart';
import 'support/app_fixture.dart' show settleOrFail;
import 'support/german_screen.dart';
import 'support/onboarding_ports.dart';

final _confirmSaved = find.byKey(
  const ValueKey('photos-pending-continue-confirm'),
);
final _leaveSaved = find.byKey(const ValueKey('photos-pending-continue-leave'));
final _start = find.byKey(const ValueKey('photos-pending-consent-start'));
final _leaveConsent = find.byKey(
  const ValueKey('photos-pending-consent-leave'),
);
final _allow = find.byKey(const ValueKey('photos-backup-onboarding-allow'));
final _skip = find.byKey(const ValueKey('photos-backup-onboarding-skip'));
final _startAgain = find.byKey(
  const ValueKey('photos-backup-onboarding-start-again'),
);
final _changedAgain = find.byKey(
  const ValueKey('photos-backup-onboarding-changed-again'),
);
final _changedLeave = find.byKey(
  const ValueKey('photos-backup-onboarding-changed-leave'),
);
final _name = find.byKey(const ValueKey('photos-backup-setup-name'));

void main() {
  late PendingContinueFixture f;
  late FakePorts fake;
  late List<BackupOnboardingOutcome> finished;
  late ExistingDeviceFolder anna;
  late WidgetTester t;
  var household = fixtureHousehold;
  var current = true;
  var clock = DateTime(2026, 12, 19, 14);
  PhotosBackupOnboardingPorts? replaced;
  Completer<void>? readGate;
  Completer<void>? householdGate;
  late PhotosBackupPendingPorts pendingPorts;
  var readAsks = 0;
  bool? savedAutomatic;
  var language = StubeLanguage.english;

  Widget flow() => MaterialApp(
    theme: StubeTheme.light(),
    builder: (_, child) =>
        StubeLanguageScope(language: language, child: child!),
    home: StubeTranslated(
      child: Scaffold(
        body: PhotosBackupOnboarding(
          scope: f.scope,
          ports: replaced ?? fake.ports,
          onFinished: finished.add,
          now: () => clock,
        ),
      ),
    ),
  );

  Future<void> settle() async {
    for (var i = 0; i < 40; i++) {
      await t.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 4)),
      );
      await t.pump();
    }
  }

  /// A saved setup. Unless [keepConfirmed], it holds no confirmed access, as one written
  /// before the access was saved, so the person is asked to consent once more.
  Future<void> prep({
    BackupPolicy policy = const BackupPolicy(),
    DateTime? since,
    Set<String>? albums,
    bool keepConfirmed = false,
  }) async {
    await t.runAsync(
      () =>
          f.prepareContinue(anna, policy: policy, since: since, albums: albums),
    );
    if (!keepConfirmed) f.rewrite((json) => json.remove('access'));
  }

  Future<void> open(WidgetTester tester) async {
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(flow());
    await settle();
  }

  /// Confirms the saved setup and answers the fresh access read with [media].
  Future<void> confirmSaved(
    LibraryAccess media, {
    bool location = true,
    int? selected,
  }) async {
    // The saved setup is a real file read, which on a loaded machine can outlast [settle].
    await settleOrFail(
      t,
      done: () => _confirmSaved.evaluate().isNotEmpty,
      what: 'the saved setup to be shown',
    );
    await t.tap(_confirmSaved);
    await settle();
    expect(fake.reads, hasLength(1));
    fake.reads.last.complete(
      access(media, location: location, selected: selected),
    );
    await settle();
  }

  /// The same ports under another signed-in session.
  /// The same ports and the same session, with the pending ports present or not.
  void rebuild({required bool pending}) {
    final ports = fake.ports;
    final c = ports.continuing!;
    replaced = PhotosBackupOnboardingPorts(
      continuing: PhotosBackupContinuePorts(
        session: c.session,
        find: c.find,
        prepareContinue: c.prepareContinue,
        startContinue: c.startContinue,
        pending: pending ? pendingPorts : null,
      ),
      readAccess: ports.readAccess,
      requestAccess: ports.requestAccess,
      showSettings: ports.showSettings,
      countItems: ports.countItems,
      suggestedDeviceName: ports.suggestedDeviceName,
      registerDevice: ports.registerDevice,
      startFirstRun: ports.startFirstRun,
    );
  }

  void swapSession({bool withPending = true}) {
    final ports = fake.ports;
    final c = ports.continuing!;
    replaced = PhotosBackupOnboardingPorts(
      continuing: PhotosBackupContinuePorts(
        session: Object(),
        find: c.find,
        prepareContinue: c.prepareContinue,
        startContinue: c.startContinue,
        pending: withPending ? c.pending : null,
      ),
      readAccess: ports.readAccess,
      requestAccess: ports.requestAccess,
      showSettings: ports.showSettings,
      countItems: ports.countItems,
      suggestedDeviceName: ports.suggestedDeviceName,
      registerDevice: ports.registerDevice,
      startFirstRun: ports.startFirstRun,
    );
  }

  setUp(() async {
    f = await fixtureForTest();
    fake = FakePorts()
      ..withContinuing = true
      ..withContinueStart = true;
    finished = [];
    household = fixtureHousehold;
    current = true;
    clock = DateTime(2026, 12, 19, 14);
    replaced = null;
    readGate = null;
    householdGate = null;
    readAsks = 0;
    anna = f.folder('Anna');
    pendingPorts = PhotosBackupPendingPorts(
      read: (scope) async {
        readAsks++;
        final read = await readPendingContinue(f.durable, scope);
        await readGate?.future;
        return read;
      },
      currentHousehold: () async {
        await householdGate?.future;
        return household;
      },
      isCurrent: () => current,
      automaticChoice: () async => savedAutomatic,
    );
    savedAutomatic = null;
    language = StubeLanguage.english;
    fake.pending = pendingPorts;
  });

  for (final german in [StubeLanguage.german, StubeLanguage.germanFormal]) {
    testWidgets('a_saved_setup_is_finished_in_${german.name}', (tester) async {
      t = tester;
      language = german;
      final formal = german == StubeLanguage.germanFormal;
      fake.automaticPhone = 'phone';
      await prep(since: DateTime(2026, 12, 1));
      household = 'stube:core:household:another';
      await open(tester);
      expect(find.textContaining('anderen Haushalt'), findsOneWidget);
      expectGerman(tester, formal: formal);

      household = fixtureHousehold;
      await tester.tap(
        find.byKey(const ValueKey('photos-pending-continue-retry')),
      );
      await settle();
      expect(find.text('Diese Sicherung weiter einrichten?'), findsOneWidget);
      for (final line in [
        'Netzwerk: Nur WLAN',
        'Im Energiesparmodus anhalten: ja',
        'Nur beim Laden: nein',
        'Videos: werden mitgesichert',
        'Gesichert wird: ab dem 1. Dezember 2026',
      ]) {
        expect(find.text(line), findsOneWidget, reason: line);
      }
      expectGerman(tester, formal: formal);

      await confirmSaved(LibraryAccess.full);
      expect(find.text('In „Anna“ sichern?'), findsOneWidget);
      expectGerman(tester, formal: formal);

      household = 'stube:core:household:another';
      await tester.tap(_start);
      await settle();
      expect(fake.prepares, isEmpty);
      expectGerman(tester, formal: formal);
    });
  }

  group('the automatic backup choice of a saved pending Continue', () {
    final automatic = find.byKey(
      const ValueKey('photos-pending-consent-automatic'),
    );

    for (final saved in <bool>[false, true]) {
      testWidgets('a choice saved as ${saved ? 'on' : 'off'} is left alone, '
          'with nothing asked', (tester) async {
        t = tester;
        fake.automaticPhone = 'iPhone';
        savedAutomatic = saved;
        await prep(keepConfirmed: true);
        await open(tester);

        await confirmSaved(LibraryAccess.full);

        expect(automatic, findsNothing);
        expect(fake.prepares.single.choice.automatic, isNull);
      });

      testWidgets('a choice saved as ${saved ? 'on' : 'off'} is left alone '
          'when the person consents', (tester) async {
        t = tester;
        fake.automaticPhone = 'iPhone';
        savedAutomatic = saved;
        await prep();
        await open(tester);
        await confirmSaved(LibraryAccess.full);

        expect(automatic, findsNothing);
        await tester.tap(_start);
        await settle();

        expect(fake.prepares.single.choice.automatic, isNull);
      });
    }

    testWidgets('a choice never made is asked, on to begin with, and nothing '
        'starts by itself', (tester) async {
      t = tester;
      fake.automaticPhone = 'iPhone';
      await prep(keepConfirmed: true);
      await open(tester);

      await confirmSaved(LibraryAccess.full);

      expect(automatic, findsOneWidget);
      expect(tester.widget<StubeSwitchTile>(automatic).value, isTrue);
      expect(fake.prepares, isEmpty, reason: 'a person must be able to answer');

      await tester.tap(_start);
      await settle();

      expect(fake.prepares.single.choice.automatic, isTrue);
    });

    testWidgets('a choice never made, turned off, is saved as off', (
      tester,
    ) async {
      t = tester;
      fake.automaticPhone = 'iPhone';
      await prep();
      await open(tester);
      await confirmSaved(LibraryAccess.full);

      await tester.tap(automatic);
      await settle();
      await tester.tap(_start);
      await settle();

      expect(fake.prepares.single.choice.automatic, isFalse);
    });

    group('a choice turned off stays off when access widens', () {
      Future<void> turnedOffAtConsent(WidgetTester tester) async {
        fake.automaticPhone = 'iPhone';
        await prep();
        await open(tester);
        await confirmSaved(LibraryAccess.limited, selected: 2);
        await tester.tap(automatic);
        await settle();
        expect(tester.widget<StubeSwitchTile>(automatic).value, isFalse);
      }

      testWidgets('while it is being prepared', (tester) async {
        t = tester;
        await turnedOffAtConsent(tester);

        await tester.tap(_start);
        await settle();
        fake.prepareReplies.single.completeError(
          OnboardingAccessBroadened(access(LibraryAccess.full)),
        );
        await settle();

        expect(tester.widget<StubeSwitchTile>(automatic).value, isFalse);
        await tester.tap(_start);
        await settle();
        expect(fake.prepares.last.choice.automatic, isFalse);
      });

      testWidgets('while it is being launched', (tester) async {
        t = tester;
        await turnedOffAtConsent(tester);

        await tester.tap(_start);
        await settle();
        fake.prepareReplies.single.complete();
        await settle();
        fake.continueStartReplies.single.completeError(
          OnboardingAccessBroadened(access(LibraryAccess.full)),
        );
        await settle();

        expect(tester.widget<StubeSwitchTile>(automatic).value, isFalse);
        await tester.tap(_start);
        await settle();
        expect(fake.prepares.last.choice.automatic, isFalse);
      });

      testWidgets('a fresh setup still starts on', (tester) async {
        t = tester;
        fake.automaticPhone = 'iPhone';
        await prep();
        await open(tester);
        await confirmSaved(LibraryAccess.limited, selected: 2);

        expect(tester.widget<StubeSwitchTile>(automatic).value, isTrue);
      });
    });

    for (final asked in <bool>[false, true]) {
      testWidgets('the picked albums of a saved setup are kept when confirmed '
          '(${asked ? 'automatic choice asked' : 'automatic choice saved'})', (
        tester,
      ) async {
        t = tester;
        fake.automaticPhone = 'iPhone';
        if (!asked) savedAutomatic = true;
        await prep(albums: {'album-1', 'album-2'});
        await open(tester);
        await confirmSaved(LibraryAccess.full);

        await tester.tap(_start);
        await settle();

        expect(fake.prepares.single.choice.albums, {'album-1', 'album-2'});
      });
    }

    testWidgets('a saved setup of all photos stays all photos', (tester) async {
      t = tester;
      fake.automaticPhone = 'iPhone';
      await prep();
      await open(tester);
      await confirmSaved(LibraryAccess.full);

      await tester.tap(_start);
      await settle();

      expect(fake.prepares.single.choice.albums, isNull);
    });

    testWidgets('where the choice is not offered, it is neither asked nor '
        'made', (tester) async {
      t = tester;
      await prep(keepConfirmed: true);
      await open(tester);

      await confirmSaved(LibraryAccess.full);

      expect(automatic, findsNothing);
      expect(fake.prepares.single.choice.automatic, isNull);
    });
  });

  group('after a restart with a saved pending Continue', () {
    testWidgets('the saved setup comes first and nothing else is called', (
      tester,
    ) async {
      t = tester;
      await prep(
        policy: const BackupPolicy(onlyWhileCharging: true),
        since: DateTime(2026, 2, 3),
      );
      await open(tester);

      expect(find.text('Photos/Anna'), findsOneWidget);
      expect(find.textContaining(anna.id), findsNothing);
      expect(find.text('Back up from: 3 Feb 2026'), findsOneWidget);
      expect(fake.calls, isEmpty, reason: 'no access read, no discovery');
      expect(finished, isEmpty);
    });

    testWidgets('confirming reads the access fresh and asks consent before '
        'anything is bound', (tester) async {
      t = tester;
      await prep(since: DateTime(2026, 2, 3));
      await open(tester);

      await confirmSaved(LibraryAccess.full);

      expect(fake.calls, ['read']);
      expect(_start, findsOneWidget);
      expect(find.text('Photos/Anna'), findsOneWidget);
      expect(find.text('Back up from: 3 Feb 2026'), findsOneWidget);
      expect(fake.prepares, isEmpty);
      expect(fake.continueStarts, isEmpty);
      expect(fake.registrations, isEmpty);
      expect(_name, findsNothing, reason: 'not the form of a new device');
    });

    testWidgets('consenting prepares and starts the exact saved folder, '
        'policy and date, once', (tester) async {
      t = tester;
      await prep(
        policy: const BackupPolicy(
          cellular: CellularUse.photosAndVideos,
          onlyWhileCharging: true,
          includeVideos: false,
        ),
        since: DateTime(2026, 2, 3),
      );
      final saved = f.record;
      await open(tester);
      await confirmSaved(LibraryAccess.limited, selected: 5);

      await tester.tap(_start);
      await settle();

      final bound = fake.prepares.single;
      expect(bound.scope, f.scope);
      expect(bound.folder.id, anna.id);
      expect(bound.folder.name, 'Anna');
      expect(bound.choice.deviceName, 'Anna');
      expect(bound.choice.policy.cellular, CellularUse.photosAndVideos);
      expect(bound.choice.policy.onlyWhileCharging, isTrue);
      expect(bound.choice.policy.includeVideos, isFalse);
      expect(bound.choice.since, DateTime(2026, 2, 3));
      expect(bound.access.media, LibraryAccess.limited);
      expect(fake.continueStarts, isEmpty);
      fake.prepareReplies.single.complete();
      await settle();

      expect(fake.continueStarts, hasLength(1));
      expect(fake.continueStarts.single, same(bound));
      fake.continueStartReplies.single.complete();
      await settle();

      expect(finished, [BackupOnboardingOutcome.continueStarted]);
      expect(fake.prepares, hasLength(1));
      expect(fake.registrations, isEmpty);
      expect(fake.calls, ['read', 'prepare', 'start-continue']);
      expect(f.record, saved, reason: 'the fake ports wrote nothing');
    });

    testWidgets('a confirmed setup needs no second consent', (tester) async {
      t = tester;
      await prep(keepConfirmed: true);
      await open(tester);

      await confirmSaved(LibraryAccess.full);

      expect(fake.calls, ['read', 'prepare']);
    });

    testWidgets('a confirmed setup asks again once more can be read', (
      tester,
    ) async {
      t = tester;
      await prep(keepConfirmed: true);
      f.rewrite(
        (json) => json['access'] = {'media': 'limited', 'location': true},
      );
      await open(tester);

      await confirmSaved(LibraryAccess.full);

      expect(_start, findsOneWidget);
      expect(fake.calls, ['read']);
    });

    testWidgets('a prepare-only caller leaves as pending', (tester) async {
      t = tester;
      fake = FakePorts()
        ..withContinuing = true
        ..pending = fake.pending;
      await prep();
      await open(tester);
      await confirmSaved(LibraryAccess.full);

      await tester.tap(_start);
      await settle();
      fake.prepareReplies.single.complete();
      await settle();

      expect(finished, [BackupOnboardingOutcome.continuePending]);
    });

    testWidgets('leaving the saved setup keeps it pending and calls nothing', (
      tester,
    ) async {
      t = tester;
      await prep();
      final saved = f.record;
      await open(tester);

      await tester.tap(_leaveSaved);
      await settle();

      expect(finished, [BackupOnboardingOutcome.continuePending]);
      expect(fake.calls, isEmpty);
      expect(f.record, saved);
    });

    testWidgets('leaving at the consent keeps it pending', (tester) async {
      t = tester;
      await prep();
      final saved = f.record;
      await open(tester);
      await confirmSaved(LibraryAccess.full);

      await tester.tap(_leaveConsent);
      await settle();

      expect(finished, [BackupOnboardingOutcome.continuePending]);
      expect(fake.calls, ['read']);
      expect(f.record, saved);
    });
  });

  group('without a pending Continue the ordinary onboarding runs', () {
    testWidgets('no record', (tester) async {
      t = tester;
      await open(tester);

      expect(fake.calls, ['read']);
      fake.reads.single.complete(access(LibraryAccess.full));
      await settle();
      expect(fake.calls, ['read', 'find']);
      expect(_confirmSaved, findsNothing);
    });

    testWidgets('a finished Continue', (tester) async {
      t = tester;
      await prep();
      f.rewrite((json) => json['state'] = 'complete');
      await open(tester);

      expect(fake.calls, ['read']);
      expect(_confirmSaved, findsNothing);
    });

    testWidgets('a new device record', (tester) async {
      t = tester;
      await t.runAsync(f.registerNewDevice);
      await open(tester);

      expect(fake.calls, ['read']);
      expect(_confirmSaved, findsNothing);
    });

    testWidgets('no pending ports at all', (tester) async {
      t = tester;
      fake = FakePorts()..withContinuing = true;
      await prep();
      await open(tester);

      expect(fake.calls, ['read']);
      expect(_confirmSaved, findsNothing);
    });
  });

  group('a saved setup that cannot be trusted is never a new device', () {
    testWidgets('an unreadable record is told and leaves the record alone', (
      tester,
    ) async {
      t = tester;
      await prep();
      f.setupFile.writeAsStringSync('not json');
      await open(tester);

      expect(find.textContaining('could not be read'), findsOneWidget);
      expect(fake.calls, isEmpty, reason: 'no discovery, no registration');
      expect(_name, findsNothing);

      await tester.tap(_leaveSaved);
      await settle();
      expect(finished, [BackupOnboardingOutcome.continuePending]);
      expect(f.record, 'not json');
    });

    testWidgets('another household is not offered and starts nothing', (
      tester,
    ) async {
      t = tester;
      await prep();
      household = 'stube:core:household:other';
      await open(tester);

      expect(_confirmSaved, findsNothing);
      expect(find.textContaining('another household'), findsOneWidget);
      expect(fake.calls, isEmpty);
    });

    testWidgets('a session that is not current is not offered', (tester) async {
      t = tester;
      await prep();
      current = false;
      await open(tester);

      expect(_confirmSaved, findsNothing);
      expect(fake.calls, isEmpty);
    });
  });

  group('the library access is read fresh and can change', () {
    testWidgets('not asked yet: the explanation first, then the consent', (
      tester,
    ) async {
      t = tester;
      await prep();
      await open(tester);
      await confirmSaved(LibraryAccess.notDetermined);

      expect(_allow, findsOneWidget);
      expect(_start, findsNothing);
      await tester.tap(_allow);
      await settle();
      expect(fake.calls, ['read', 'request']);
      fake.requests.single.complete(access(LibraryAccess.full));
      await settle();

      expect(_start, findsOneWidget);
      expect(fake.prepares, isEmpty);
    });

    testWidgets('denied: nothing can be started and leaving keeps it pending', (
      tester,
    ) async {
      t = tester;
      await prep();
      await open(tester);
      await confirmSaved(LibraryAccess.denied);

      expect(_start, findsNothing);
      expect(fake.prepares, isEmpty);
      await tester.tap(_skip);
      await settle();

      expect(finished, [BackupOnboardingOutcome.continuePending]);
    });

    testWidgets('withdrawn after the consent screen: the port refuses and '
        'nothing starts', (tester) async {
      t = tester;
      await prep();
      await open(tester);
      await confirmSaved(LibraryAccess.full);

      await tester.tap(_start);
      await settle();
      fake.prepareReplies.single.completeError(StateError('access lost'));
      await settle();

      expect(find.textContaining('could not be'), findsWidgets);
      expect(fake.continueStarts, isEmpty);
      expect(finished, isEmpty);
      expect(_start, findsOneWidget, reason: 'the person can try again');
    });

    testWidgets('broader access before the bind asks for the consent again', (
      tester,
    ) async {
      t = tester;
      await prep();
      await open(tester);
      await confirmSaved(LibraryAccess.limited, selected: 2);

      await tester.tap(_start);
      await settle();
      fake.prepareReplies.single.completeError(
        OnboardingAccessBroadened(access(LibraryAccess.full)),
      );
      await settle();

      expect(fake.prepares, hasLength(1));
      expect(_start, findsOneWidget);
      expect(
        find.textContaining('Allowed to read all photos and videos'),
        findsOneWidget,
      );
      expect(fake.continueStarts, isEmpty);

      await tester.tap(_start);
      await settle();
      expect(fake.prepares, hasLength(2));
      expect(fake.prepares.last.access.media, LibraryAccess.full);
      expect(fake.prepares.last.folder.id, anna.id);
      expect(fake.prepares.last.choice.since, isNull);
    });

    testWidgets('broader access at the start asks for the consent again and '
        'binds under it', (tester) async {
      t = tester;
      await prep(since: DateTime(2026, 2, 3));
      await open(tester);
      await confirmSaved(LibraryAccess.limited, selected: 2);
      await tester.tap(_start);
      await settle();
      fake.prepareReplies.single.complete();
      await settle();

      fake.continueStartReplies.single.completeError(
        OnboardingAccessBroadened(access(LibraryAccess.full)),
      );
      await settle();

      expect(_start, findsOneWidget);
      expect(fake.prepares, hasLength(1));
      await tester.tap(_start);
      await settle();
      expect(fake.prepares, hasLength(2));
      expect(fake.prepares.last.folder.id, anna.id);
      expect(fake.prepares.last.choice.since, DateTime(2026, 2, 3));
    });
  });

  group('the saved setup is looked at again before anything is bound', () {
    Future<void> atConsent(WidgetTester tester) async {
      await prep(since: DateTime(2026, 2, 3));
      await open(tester);
      await confirmSaved(LibraryAccess.full);
      expect(_start, findsOneWidget);
      readAsks = 0;
    }

    testWidgets('a session that stopped being current', (tester) async {
      t = tester;
      await atConsent(tester);
      current = false;

      await tester.tap(_start);
      await settle();

      expect(fake.prepares, isEmpty);
      expect(finished, isEmpty);
      expect(_start, findsNothing);
      expect(fake.calls, ['read']);
    });

    testWidgets('another household', (tester) async {
      t = tester;
      await atConsent(tester);
      household = 'stube:core:household:other';

      await tester.tap(_start);
      await settle();

      expect(fake.prepares, isEmpty);
      expect(_start, findsNothing);
    });

    testWidgets('a changed policy goes back to be confirmed again', (
      tester,
    ) async {
      t = tester;
      await atConsent(tester);
      f.rewrite((json) {
        final policy = Map<String, Object?>.of(
          json['policy']! as Map<String, Object?>,
        );
        policy['onlyWhileCharging'] = true;
        json['policy'] = policy;
      });

      await tester.tap(_start);
      await settle();

      expect(fake.prepares, isEmpty);
      expect(_confirmSaved, findsOneWidget);
      expect(find.text('Only while charging: yes'), findsOneWidget);
      expect(fake.reads, hasLength(1), reason: 'no new read until confirmed');
    });

    testWidgets('the same name with another folder id', (tester) async {
      t = tester;
      await atConsent(tester);
      final other = f.folder('Anna');
      f.rewrite((json) => json['continueFolderId'] = other.id);

      await tester.tap(_start);
      await settle();

      expect(fake.prepares, isEmpty);
      expect(_confirmSaved, findsOneWidget, reason: 'shown again to confirm');
    });

    testWidgets('a record made unreadable', (tester) async {
      t = tester;
      await atConsent(tester);
      f.setupFile.writeAsStringSync('not json');

      await tester.tap(_start);
      await settle();

      expect(fake.prepares, isEmpty);
      expect(find.textContaining('could not be read'), findsOneWidget);
      expect(_name, findsNothing);
      expect(f.record, 'not json');
    });

    testWidgets('a record gone is not a start and not a silent new device', (
      tester,
    ) async {
      t = tester;
      await atConsent(tester);
      f.setupFile.deleteSync();

      await tester.tap(_start);
      await settle();

      expect(fake.prepares, isEmpty);
      expect(fake.registrations, isEmpty);
      expect(finished, isEmpty);
    });

    testWidgets('leaving while the saved setup is being read starts nothing', (
      tester,
    ) async {
      t = tester;
      await atConsent(tester);
      final gate = readGate = Completer<void>();

      await tester.tap(_start);
      await settle();
      await tester.tap(_leaveConsent);
      await settle();
      gate.complete();
      await settle();

      expect(finished, [BackupOnboardingOutcome.continuePending]);
      expect(fake.prepares, isEmpty);
    });

    testWidgets('a session replaced while the saved setup is being read '
        'starts nothing', (tester) async {
      t = tester;
      await atConsent(tester);
      final gate = readGate = Completer<void>();

      await tester.tap(_start);
      await settle();
      swapSession();
      await tester.pumpWidget(flow());
      await settle();
      readGate = null;
      gate.complete();
      await settle();

      expect(fake.prepares, isEmpty);
      expect(finished, isEmpty);
    });

    testWidgets('a session that stops being current while the saved setup is '
        'being read starts nothing', (tester) async {
      t = tester;
      await atConsent(tester);
      final gate = readGate = Completer<void>();

      await tester.tap(_start);
      await settle();
      current = false;
      gate.complete();
      await settle();

      expect(fake.prepares, isEmpty);
      expect(finished, isEmpty);
    });

    testWidgets('leaving while the household is being asked starts nothing', (
      tester,
    ) async {
      t = tester;
      await atConsent(tester);
      final gate = householdGate = Completer<void>();

      await tester.tap(_start);
      await settle();
      await tester.tap(_leaveConsent);
      await settle();
      gate.complete();
      await settle();

      expect(finished, [BackupOnboardingOutcome.continuePending]);
      expect(
        readAsks,
        0,
        reason: 'the saved setup is read last, at the handoff',
      );
      expect(fake.prepares, isEmpty);
    });

    testWidgets('a session that stops being current while the household is '
        'being asked starts nothing', (tester) async {
      t = tester;
      await atConsent(tester);
      final gate = householdGate = Completer<void>();

      await tester.tap(_start);
      await settle();
      current = false;
      gate.complete();
      await settle();

      expect(fake.prepares, isEmpty);
      expect(finished, isEmpty);
    });

    testWidgets('an unknown household starts nothing', (tester) async {
      t = tester;
      await atConsent(tester);
      household = '  ';

      await tester.tap(_start);
      await settle();

      expect(fake.prepares, isEmpty);
    });

    testWidgets('a session replaced while the household is being asked '
        'starts nothing', (tester) async {
      t = tester;
      await atConsent(tester);
      final gate = householdGate = Completer<void>();

      await tester.tap(_start);
      await settle();
      swapSession();
      householdGate = null;
      await tester.pumpWidget(flow());
      await settle();
      gate.complete();
      await settle();

      expect(fake.prepares, isEmpty);
      expect(finished, isEmpty);
    });

    testWidgets('a session replaced by ports with nothing to resume leaves '
        'no consent behind', (tester) async {
      t = tester;
      await atConsent(tester);

      swapSession(withPending: false);
      await tester.pumpWidget(flow());
      await settle();
      expect(fake.reads, hasLength(2));
      fake.reads.last.complete(access(LibraryAccess.full));
      await settle();

      expect(_start, findsNothing);
      expect(fake.prepares, isEmpty);
    });

    testWidgets(
      'a session replaced at the consent starts over and asks again',
      (tester) async {
        t = tester;
        await atConsent(tester);

        swapSession();
        await tester.pumpWidget(flow());
        await settle();

        expect(_start, findsNothing);
        expect(_confirmSaved, findsOneWidget);
        expect(fake.prepares, isEmpty);
      },
    );
  });

  group('no duplicate start', () {
    testWidgets('two presses in one frame prepare once', (tester) async {
      t = tester;
      await prep();
      await open(tester);
      await confirmSaved(LibraryAccess.full);

      await tester.tap(_start);
      await tester.tap(_start, warnIfMissed: false);
      await settle();

      expect(fake.prepares, hasLength(1));
    });

    testWidgets('a failed start is tried again without binding again', (
      tester,
    ) async {
      t = tester;
      await prep();
      await open(tester);
      await confirmSaved(LibraryAccess.full);
      await tester.tap(_start);
      await settle();
      fake.prepareReplies.single.complete();
      await settle();

      fake.continueStartReplies.single.completeError(StateError('no'));
      await settle();
      expect(find.textContaining('did not start'), findsOneWidget);
      await tester.tap(_startAgain);
      await settle();

      expect(fake.prepares, hasLength(1));
      expect(fake.continueStarts, hasLength(2));
      fake.continueStartReplies.last.complete();
      await settle();
      expect(finished, [BackupOnboardingOutcome.continueStarted]);
    });

    testWidgets('a replaced session drops the answer in flight', (
      tester,
    ) async {
      t = tester;
      await prep();
      await open(tester);
      await confirmSaved(LibraryAccess.full);
      await tester.tap(_start);
      await settle();
      expect(fake.prepares, hasLength(1));

      swapSession();
      await tester.pumpWidget(flow());
      await settle();
      fake.prepareReplies.single.complete();
      await settle();

      expect(fake.continueStarts, isEmpty);
      expect(finished, isEmpty);
      expect(_confirmSaved, findsOneWidget, reason: 'starts over, asks again');
    });
  });

  group('a folder that cannot be continued keeps the saved setup', () {
    testWidgets('gone: no choice, no new device, still that folder', (
      tester,
    ) async {
      t = tester;
      await prep();
      await open(tester);
      await confirmSaved(LibraryAccess.full);
      await tester.tap(_start);
      await settle();

      fake.prepareReplies.single.completeError(
        const OnboardingContinueFolderGone(),
      );
      await settle();

      expect(find.textContaining('Choose again'), findsNothing);
      expect(
        find.textContaining('cannot be continued right now'),
        findsOneWidget,
      );
      expect(find.textContaining('That folder changed'), findsNothing);
      expect(fake.calls, ['read', 'prepare'], reason: 'no discovery');
      expect(_start, findsOneWidget);
      expect(find.text('Photos/Anna'), findsOneWidget);
      expect(_name, findsNothing);
      expect(finished, isEmpty);
    });

    testWidgets('pinned: same', (tester) async {
      t = tester;
      await prep();
      await open(tester);
      await confirmSaved(LibraryAccess.full);
      await tester.tap(_start);
      await settle();

      fake.prepareReplies.single.completeError(
        const OnboardingContinuePinned(),
      );
      await settle();

      expect(fake.calls, ['read', 'prepare']);
      expect(_start, findsOneWidget);
      expect(
        find.textContaining('cannot be continued right now'),
        findsOneWidget,
      );
    });
  });

  group('the pending ports can come and go under the same session', () {
    testWidgets('removed while the saved setup is on screen: the ordinary '
        'flow, nothing dereferenced', (tester) async {
      t = tester;
      await prep();
      await open(tester);
      expect(_confirmSaved, findsOneWidget);

      rebuild(pending: false);
      await tester.pumpWidget(flow());
      await settle();

      expect(_confirmSaved, findsNothing);
      expect(fake.reads, hasLength(1));
      fake.reads.single.complete(access(LibraryAccess.full));
      await settle();
      expect(fake.calls, ['read', 'find']);
      expect(tester.takeException(), isNull);
    });

    testWidgets('removed while the saved setup is being read: the old answer '
        'moves nothing', (tester) async {
      t = tester;
      await prep();
      final gate = readGate = Completer<void>();
      await open(tester);

      rebuild(pending: false);
      await tester.pumpWidget(flow());
      await settle();
      readGate = null;
      gate.complete();
      await settle();

      expect(_confirmSaved, findsNothing);
      expect(fake.reads, hasLength(1), reason: 'the ordinary read, once');
      expect(fake.prepares, isEmpty);
      expect(finished, isEmpty);
    });

    testWidgets('removed at the consent: no consent is left behind', (
      tester,
    ) async {
      t = tester;
      await prep();
      await open(tester);
      await confirmSaved(LibraryAccess.full);
      expect(_start, findsOneWidget);

      rebuild(pending: false);
      await tester.pumpWidget(flow());
      await settle();
      expect(_start, findsNothing);
      fake.reads.last.complete(access(LibraryAccess.full));
      await settle();

      expect(_start, findsNothing);
      expect(fake.prepares, isEmpty);
    });

    testWidgets('added while the ordinary access read is out: recovery comes '
        'first and the old answer is dropped', (tester) async {
      t = tester;
      await prep();
      fake.pending = null;
      await open(tester);
      expect(fake.reads, hasLength(1));

      rebuild(pending: true);
      await tester.pumpWidget(flow());
      await settle();
      fake.reads.first.complete(access(LibraryAccess.full));
      await settle();

      expect(_confirmSaved, findsOneWidget);
      expect(fake.calls, ['read'], reason: 'no discovery from the old answer');
    });
  });

  group('our own preparation rewrites the saved setup', () {
    Future<void> prepareAndBroaden(WidgetTester tester) async {
      await prep(since: DateTime(2026, 2, 3));
      await open(tester);
      await confirmSaved(LibraryAccess.limited, selected: 2);
      await tester.tap(_start);
      await settle();
      // The real registration binds the saved folder again, stamping a later confirmation.
      f.advanceClock();
      await t.runAsync(
        () => f.prepareContinue(anna, since: DateTime(2026, 2, 3)),
      );
      fake.prepareReplies.single.complete();
      await settle();
      fake.continueStartReplies.single.completeError(
        OnboardingAccessBroadened(access(LibraryAccess.full)),
      );
      await settle();
      expect(_start, findsOneWidget, reason: 'consent again, explicitly');
    }

    testWidgets('an explicit new consent launches once with the new grant', (
      tester,
    ) async {
      t = tester;
      await prepareAndBroaden(tester);
      f.advanceClock();
      await t.runAsync(
        () => f.prepareContinue(anna, since: DateTime(2026, 2, 3)),
      );

      await tester.tap(_start);
      await settle();

      expect(_confirmSaved, findsNothing, reason: 'not refused as changed');
      expect(fake.prepares, hasLength(2));
      expect(fake.prepares.last.access.media, LibraryAccess.full);
      expect(fake.prepares.last.folder.id, anna.id);
      expect(fake.prepares.last.choice.since, DateTime(2026, 2, 3));
      fake.prepareReplies.last.complete();
      await settle();
      expect(fake.continueStarts, hasLength(2));
      fake.continueStartReplies.last.complete();
      await settle();
      expect(finished, [BackupOnboardingOutcome.continueStarted]);
      expect(fake.continueStarts, hasLength(2));
    });

    testWidgets('the rewrite is accepted without another rewrite too', (
      tester,
    ) async {
      t = tester;
      await prepareAndBroaden(tester);

      await tester.tap(_start);
      await settle();

      expect(_confirmSaved, findsNothing);
      expect(fake.prepares, hasLength(2));
    });

    testWidgets('an unrelated replacement after it is still refused', (
      tester,
    ) async {
      t = tester;
      await prepareAndBroaden(tester);
      final other = f.folder('Anna');
      f.rewrite((json) => json['continueFolderId'] = other.id);

      await tester.tap(_start);
      await settle();

      expect(fake.prepares, hasLength(1));
      expect(_confirmSaved, findsOneWidget, reason: 'shown again to confirm');
    });

    testWidgets('a changed policy after it is still refused', (tester) async {
      t = tester;
      await prepareAndBroaden(tester);
      f.rewrite((json) {
        final policy = Map<String, Object?>.of(
          json['policy']! as Map<String, Object?>,
        );
        policy['onlyWhileCharging'] = true;
        json['policy'] = policy;
      });

      await tester.tap(_start);
      await settle();

      expect(fake.prepares, hasLength(1));
      expect(find.text('Only while charging: yes'), findsOneWidget);
    });

    testWidgets('an earlier confirmation time is not a rewrite of ours', (
      tester,
    ) async {
      t = tester;
      await prepareAndBroaden(tester);
      f.rewrite((json) => json['confirmedAt'] = 1000);

      await tester.tap(_start);
      await settle();

      expect(fake.prepares, hasLength(1));
    });

    testWidgets('a rewrite by someone else before any of ours is refused', (
      tester,
    ) async {
      t = tester;
      await prep(since: DateTime(2026, 2, 3));
      await open(tester);
      await confirmSaved(LibraryAccess.full);
      f.advanceClock();
      await t.runAsync(
        () => f.prepareContinue(anna, since: DateTime(2026, 2, 3)),
      );

      await tester.tap(_start);
      await settle();

      expect(fake.prepares, isEmpty);
      expect(_confirmSaved, findsOneWidget, reason: 'shown again to confirm');
    });
  });

  group('the saved setup is read last, at the handoff', () {
    Future<void> atConsent(WidgetTester tester) async {
      await prep(since: DateTime(2026, 2, 3));
      await open(tester);
      await confirmSaved(LibraryAccess.full);
      readAsks = 0;
    }

    testWidgets('a policy replaced while the household is being asked is '
        'neither started nor overwritten', (tester) async {
      t = tester;
      await atConsent(tester);
      final gate = householdGate = Completer<void>();

      await tester.tap(_start);
      await settle();
      f.rewrite((json) {
        final policy = Map<String, Object?>.of(
          json['policy']! as Map<String, Object?>,
        );
        policy['onlyWhileCharging'] = true;
        json['policy'] = policy;
      });
      final replaced = f.record;
      householdGate = null;
      gate.complete();
      await settle();

      expect(fake.prepares, isEmpty);
      expect(fake.continueStarts, isEmpty);
      expect(f.record, replaced);
      expect(find.text('Only while charging: yes'), findsOneWidget);
      expect(_confirmSaved, findsOneWidget);
    });

    testWidgets('a record removed while the household is being asked is told '
        'and never the ordinary onboarding', (tester) async {
      t = tester;
      await atConsent(tester);
      final gate = householdGate = Completer<void>();

      await tester.tap(_start);
      await settle();
      f.setupFile.deleteSync();
      householdGate = null;
      gate.complete();
      await settle();

      expect(find.textContaining('not there any more'), findsOneWidget);
      expect(_changedLeave, findsOneWidget);
      expect(_name, findsNothing);
      expect(fake.calls, ['read'], reason: 'no second read, no discovery');
      expect(fake.prepares, isEmpty);
      expect(finished, isEmpty);

      await tester.tap(_changedLeave);
      await settle();
      expect(finished, [BackupOnboardingOutcome.skipped]);
    });

    testWidgets('looking again still never becomes the ordinary onboarding', (
      tester,
    ) async {
      t = tester;
      await atConsent(tester);
      f.setupFile.deleteSync();
      await tester.tap(_start);
      await settle();
      expect(_changedAgain, findsOneWidget);

      await tester.tap(_changedAgain);
      await settle();

      expect(find.textContaining('not there any more'), findsOneWidget);
      expect(fake.calls, ['read']);
      expect(_name, findsNothing);
    });

    testWidgets('looking again finds the setup if it is back', (tester) async {
      t = tester;
      await atConsent(tester);
      final saved = f.record;
      f.setupFile.deleteSync();
      await tester.tap(_start);
      await settle();
      f.setupFile.writeAsStringSync(saved);

      await tester.tap(_changedAgain);
      await settle();

      expect(_confirmSaved, findsOneWidget);
    });

    testWidgets('a record finished while the household is being asked', (
      tester,
    ) async {
      t = tester;
      await atConsent(tester);
      final gate = householdGate = Completer<void>();

      await tester.tap(_start);
      await settle();
      f.rewrite((json) => json['state'] = 'complete');
      householdGate = null;
      gate.complete();
      await settle();

      expect(find.textContaining('not there any more'), findsOneWidget);
      expect(fake.prepares, isEmpty);
      expect(fake.calls, ['read']);
    });
  });
}
