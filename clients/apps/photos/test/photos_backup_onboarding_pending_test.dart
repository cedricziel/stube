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
  var householdAsks = 0;

  Widget flow() => MaterialApp(
    theme: StubeTheme.light(),
    home: Scaffold(
      body: PhotosBackupOnboarding(
        scope: f.scope,
        ports: replaced ?? fake.ports,
        onFinished: finished.add,
        now: () => clock,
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

  Future<void> prep({
    BackupPolicy policy = const BackupPolicy(),
    DateTime? since,
  }) async {
    await t.runAsync(
      () => f.prepareContinue(anna, policy: policy, since: since),
    );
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
    await t.tap(_confirmSaved);
    await settle();
    expect(fake.reads, hasLength(1));
    fake.reads.last.complete(
      access(media, location: location, selected: selected),
    );
    await settle();
  }

  /// The same ports under another signed-in session.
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
    householdAsks = 0;
    anna = f.folder('Anna');
    fake.pending = PhotosBackupPendingPorts(
      read: (scope) async {
        final read = await readPendingContinue(f.durable, scope);
        await readGate?.future;
        return read;
      },
      currentHousehold: () async {
        householdAsks++;
        await householdGate?.future;
        return household;
      },
      isCurrent: () => current,
    );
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
      expect(find.text(anna.id), findsOneWidget);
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
      householdAsks = 0;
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
      expect(find.text(other.id), findsOneWidget);
      expect(find.text(anna.id), findsNothing);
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
      expect(householdAsks, 0, reason: 'dropped before the household is asked');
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

      expect(
        householdAsks,
        1,
        reason: 'only the restarted view asks, not the dropped launch',
      );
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

      expect(householdAsks, 0, reason: 'dropped before the household is asked');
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
}
