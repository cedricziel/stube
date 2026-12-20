// A Continue that starts its first run inside the onboarding flow (mobile-apps 17.2p): when the
// ports carry a start callback, a bound Continue is launched with the exact submission that was
// confirmed, and the flow leaves as "started" (a run accepted, not a backup done). Without the
// callback the flow is prepare-only and leaves as pending. Every port is a fake; nothing is
// registered, bound, read or uploaded.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/existing_device_folders.dart';
import 'package:photos/backup/library_source.dart' show LibraryAccess;
import 'package:photos/photos_backup_onboarding.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/onboarding_ports.dart';

const _alex = AccountScope(server: 'https://home.example', account: 'alex');
const _bea = AccountScope(server: 'https://second.example', account: 'bea');
const _anna = ExistingDeviceFolder(
  id: 'stube:files:folder:00000000-0000-4000-8000-000000000001',
  name: "Anna's iPhone",
);

final _continueAnna = find.byKey(
  ValueKey('photos-existing-folder-continue-${_anna.id}'),
);
final _name = find.byKey(const ValueKey('photos-backup-setup-name'));
final _submit = find.byKey(const ValueKey('photos-backup-setup-submit'));
final _back = find.byKey(const ValueKey('photos-backup-setup-back'));
final _fromAll = find.byKey(const ValueKey('photos-backup-setup-from-all'));
final _skip = find.byKey(const ValueKey('photos-backup-onboarding-skip'));
final _again = find.byKey(
  const ValueKey('photos-backup-onboarding-start-again'),
);
final _leave = find.byKey(const ValueKey('photos-backup-onboarding-leave'));
final _notStarted = find.textContaining('did not start');

void main() {
  late FakePorts fake;
  late List<BackupOnboardingOutcome> finished;
  final clock = DateTime(2026, 12, 19, 14);

  FakePorts continuing({bool start = true}) => FakePorts()
    ..withContinuing = true
    ..withContinueStart = start;

  setUp(() {
    fake = continuing();
    finished = [];
  });

  Widget flow({AccountScope scope = _alex, FakePorts? ports}) => MaterialApp(
    theme: StubeTheme.light(),
    home: Scaffold(
      body: PhotosBackupOnboarding(
        scope: scope,
        ports: (ports ?? fake).ports,
        onFinished: finished.add,
        now: () => clock,
      ),
    ),
  );

  void tall(WidgetTester tester) {
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
  }

  Future<void> openContinueForm(WidgetTester tester) async {
    tall(tester);
    await tester.pumpWidget(flow());
    fake.reads.last.complete(access(LibraryAccess.limited));
    await tester.pump();
    fake.finds.last.complete(const DeviceFoldersFound([_anna]));
    await tester.pump();
    await tester.tap(_continueAnna);
    await tester.pump();
  }

  /// Chooses a policy that is not the default, so a lost setting would show.
  Future<void> chooseNonDefaults(WidgetTester tester) async {
    await tester.tap(find.text('Wi-Fi and mobile data for photos'));
    await tester.pump();
    await tester.tap(find.text('Include videos'));
    await tester.pump();
    await tester.tap(_fromAll);
    await tester.pump();
  }

  void expectChosen(BackupContinueSubmission sent) {
    expect(sent.folder.id, _anna.id);
    expect(sent.choice.deviceName, _anna.name);
    expect(sent.choice.policy.cellular, CellularUse.photos);
    expect(sent.choice.policy.includeVideos, isFalse);
    expect(sent.choice.since, isNull);
  }

  /// Confirms the form and answers the preparation, leaving the start asked.
  Future<void> confirmAndBind(WidgetTester tester) async {
    await openContinueForm(tester);
    await chooseNonDefaults(tester);
    await tester.tap(_submit);
    await tester.pump();
    fake.prepareReplies.single.complete();
    await tester.pump();
  }

  group('without a start callback', () {
    testWidgets('the flow is prepare-only and leaves as pending', (
      tester,
    ) async {
      fake = continuing(start: false);
      await openContinueForm(tester);
      await tester.tap(_submit);
      await tester.pump();
      fake.prepareReplies.single.complete();
      await tester.pump();

      expect(finished, [BackupOnboardingOutcome.continuePending]);
      expect(fake.continueStarts, isEmpty);
      expect(fake.starts, isEmpty);
    });
  });

  group('with a start callback', () {
    testWidgets('nothing is started before the Continue is bound', (
      tester,
    ) async {
      await openContinueForm(tester);
      await tester.tap(_submit);
      await tester.pump();

      expect(fake.prepares, hasLength(1));
      expect(fake.continueStarts, isEmpty);
      expect(finished, isEmpty);
    });

    testWidgets('starts with the exact submission that was confirmed, once', (
      tester,
    ) async {
      await confirmAndBind(tester);

      final confirmed = fake.prepares.single;
      expect(fake.continueStarts, hasLength(1));
      final started = fake.continueStarts.single;
      expect(started, same(confirmed));
      expectChosen(started);
      expect(started.access.media, LibraryAccess.limited);
      expect(started.scope, _alex);
      expect(fake.calls.last, 'start-continue');
      expect(find.text('Starting your backup…'), findsOneWidget);
      expect(finished, isEmpty, reason: 'not before the run was accepted');
      expect(fake.registrations, isEmpty);
      expect(fake.starts, isEmpty, reason: 'not the new-device start');
    });

    testWidgets('an accepted launch finishes as started, never as pending or '
        'done', (tester) async {
      await confirmAndBind(tester);
      fake.continueStartReplies.single.complete();
      await tester.pump();

      expect(finished, [BackupOnboardingOutcome.continueStarted]);
      expect(fake.prepares, hasLength(1));
    });

    testWidgets('skipping is not offered while the launch is out', (
      tester,
    ) async {
      await confirmAndBind(tester);

      expect(_skip, findsNothing, reason: 'something is bound');
      expect(
        tester.widget<FilledButton>(_again).onPressed,
        isNull,
        reason: 'nothing to press while it starts',
      );
      expect(tester.widget<TextButton>(_leave).onPressed, isNull);
    });

    testWidgets('a failed launch is retried without preparing again', (
      tester,
    ) async {
      await confirmAndBind(tester);
      fake.continueStartReplies.single.completeError(StateError('later'));
      await tester.pump();

      expect(_notStarted, findsOneWidget);
      expect(finished, isEmpty);
      await tester.tap(_again);
      await tester.pump();

      expect(fake.prepares, hasLength(1), reason: 'bound once');
      expect(fake.registrations, isEmpty);
      expect(fake.continueStarts, hasLength(2));
      expect(fake.continueStarts.last, same(fake.prepares.single));
      fake.continueStartReplies.last.complete();
      await tester.pump();
      expect(finished, [BackupOnboardingOutcome.continueStarted]);
    });

    testWidgets('leaving after a failed launch says it is bound, not started', (
      tester,
    ) async {
      await confirmAndBind(tester);
      fake.continueStartReplies.single.completeError(StateError('later'));
      await tester.pump();
      await tester.tap(_leave);
      await tester.pump();

      expect(finished, [BackupOnboardingOutcome.continuePending]);
      expect(fake.continueStarts, hasLength(1));
    });

    testWidgets('pressing "try again" twice launches once', (tester) async {
      await confirmAndBind(tester);
      fake.continueStartReplies.single.completeError(StateError('later'));
      await tester.pump();

      await tester.tap(_again);
      await tester.tap(_again, warnIfMissed: false);
      await tester.pump();
      await tester.tap(_again, warnIfMissed: false);
      await tester.pump();

      expect(fake.continueStarts, hasLength(2));
    });

    testWidgets('a double tap on the form binds once and launches once', (
      tester,
    ) async {
      await openContinueForm(tester);
      await tester.tap(_submit);
      await tester.tap(_submit, warnIfMissed: false);
      await tester.pump();
      expect(fake.prepares, hasLength(1));
      fake.prepareReplies.single.complete();
      await tester.pump();

      expect(fake.prepares, hasLength(1));
      expect(fake.continueStarts, hasLength(1));
    });
  });

  group('access that grew before the launch', () {
    Future<void> broadenedAtStart(WidgetTester tester) async {
      await confirmAndBind(tester);
      fake.continueStartReplies.single.completeError(
        OnboardingAccessBroadened(access(LibraryAccess.full)),
      );
      await tester.pump();
    }

    testWidgets('shows the same folder again with what was chosen, and '
        'launches nothing by itself', (tester) async {
      await broadenedAtStart(tester);

      expect(
        find.textContaining('changed before your backup started'),
        findsOneWidget,
      );
      expect(find.text('Photos/${_anna.name}'), findsOneWidget);
      expect(_name, findsNothing);
      expect(_back, findsNothing, reason: 'the setup is kept for this folder');
      expect(_notStarted, findsNothing);
      expect(finished, isEmpty);
      expect(fake.prepares, hasLength(1));
      expect(fake.continueStarts, hasLength(1));
      expect(fake.finds, hasLength(1), reason: 'no redirect to the choice');
    });

    testWidgets('an explicit confirmation binds again under the new access, '
        'preserving folder, policy and date, then launches that', (
      tester,
    ) async {
      await broadenedAtStart(tester);
      await tester.tap(_submit);
      await tester.pump();

      expect(fake.prepares, hasLength(2));
      final again = fake.prepares.last;
      expectChosen(again);
      expect(again.access.media, LibraryAccess.full);
      expect(fake.continueStarts, hasLength(1), reason: 'bound first');
      fake.prepareReplies.last.complete();
      await tester.pump();

      expect(fake.continueStarts, hasLength(2));
      expect(fake.continueStarts.last, same(again));
      fake.continueStartReplies.last.complete();
      await tester.pump();
      expect(finished, [BackupOnboardingOutcome.continueStarted]);
      expect(fake.registrations, isEmpty);
    });

    testWidgets('a second broadening asks again rather than looping', (
      tester,
    ) async {
      await broadenedAtStart(tester);
      await tester.tap(_submit);
      await tester.pump();
      fake.prepareReplies.last.complete();
      await tester.pump();
      fake.continueStartReplies.last.completeError(
        OnboardingAccessBroadened(access(LibraryAccess.full)),
      );
      await tester.pump();

      expect(_submit, findsOneWidget);
      expect(fake.prepares, hasLength(2));
      expect(fake.continueStarts, hasLength(2));
    });
  });

  group('leaving the form of a Continue that is bound', () {
    final formSkip = find.byKey(const ValueKey('photos-backup-setup-skip'));

    void expectOnlyPending() {
      expect(finished, [BackupOnboardingOutcome.continuePending]);
    }

    testWidgets('skipping after access grew at the start says pending, '
        'binds and launches nothing more', (tester) async {
      await confirmAndBind(tester);
      fake.continueStartReplies.single.completeError(
        OnboardingAccessBroadened(access(LibraryAccess.full)),
      );
      await tester.pump();
      final calls = [...fake.calls];

      await tester.tap(formSkip);
      await tester.pump();

      expectOnlyPending();
      expect(fake.calls, calls, reason: 'no further port call');
      expect(fake.prepares, hasLength(1));
      expect(fake.continueStarts, hasLength(1));
      expect(fake.registrations, isEmpty);
    });

    testWidgets('skipping after a re-confirmation whose launch grew again '
        'says pending', (tester) async {
      await confirmAndBind(tester);
      fake.continueStartReplies.single.completeError(
        OnboardingAccessBroadened(access(LibraryAccess.full)),
      );
      await tester.pump();
      await tester.tap(_submit);
      await tester.pump();
      fake.prepareReplies.last.complete();
      await tester.pump();
      fake.continueStartReplies.last.completeError(
        OnboardingAccessBroadened(access(LibraryAccess.full)),
      );
      await tester.pump();

      await tester.tap(formSkip);
      await tester.pump();

      expectOnlyPending();
      expect(fake.prepares, hasLength(2));
      expect(fake.continueStarts, hasLength(2));
    });

    testWidgets('skipping the pinned retry of a saved setup says pending', (
      tester,
    ) async {
      await openContinueForm(tester);
      await tester.tap(_submit);
      await tester.pump();
      fake.prepareReplies.single.completeError(
        const OnboardingContinuePinned(),
      );
      await tester.pump();
      final calls = [...fake.calls];

      await tester.tap(formSkip);
      await tester.pump();

      expectOnlyPending();
      expect(fake.calls, calls);
      expect(fake.continueStarts, isEmpty);
    });

    testWidgets('access that grew while binding, with nothing saved, still '
        'skips as nothing done', (tester) async {
      await openContinueForm(tester);
      await tester.tap(_submit);
      await tester.pump();
      fake.prepareReplies.single.completeError(
        OnboardingAccessBroadened(access(LibraryAccess.full)),
      );
      await tester.pump();

      await tester.tap(formSkip);
      await tester.pump();

      expect(finished, [BackupOnboardingOutcome.skipped]);
      expect(fake.continueStarts, isEmpty);
    });

    testWidgets('skipping from the choice is still nothing done', (
      tester,
    ) async {
      tall(tester);
      await tester.pumpWidget(flow());
      fake.reads.last.complete(access(LibraryAccess.limited));
      await tester.pump();
      fake.finds.last.complete(const DeviceFoldersFound([_anna]));
      await tester.pump();
      await tester.tap(
        find.byKey(const ValueKey('photos-existing-folder-skip')),
      );
      await tester.pump();

      expect(finished, [BackupOnboardingOutcome.skipped]);
    });
  });

  group('the flow ending under a launch', () {
    testWidgets('disposed while binding, nothing is launched or reported', (
      tester,
    ) async {
      await openContinueForm(tester);
      await tester.tap(_submit);
      await tester.pump();
      await tester.pumpWidget(const SizedBox());
      fake.prepareReplies.single.complete();
      await tester.pump();

      expect(fake.continueStarts, isEmpty);
      expect(finished, isEmpty);
    });

    testWidgets('disposed while launching, the late answer reports nothing', (
      tester,
    ) async {
      await confirmAndBind(tester);
      await tester.pumpWidget(const SizedBox());
      fake.continueStartReplies.single.complete();
      await tester.pump();

      expect(finished, isEmpty);
      expect(tester.takeException(), isNull);
    });

    testWidgets('a failure after disposal is dropped as well', (tester) async {
      await confirmAndBind(tester);
      await tester.pumpWidget(const SizedBox());
      fake.continueStartReplies.single.completeError(StateError('later'));
      await tester.pump();

      expect(finished, isEmpty);
      expect(tester.takeException(), isNull);
    });

    testWidgets('another session while binding launches nothing', (
      tester,
    ) async {
      await openContinueForm(tester);
      await tester.tap(_submit);
      await tester.pump();
      final next = continuing();
      await tester.pumpWidget(flow(ports: next));
      fake.prepareReplies.single.complete();
      await tester.pump();

      expect(fake.continueStarts, isEmpty);
      expect(next.continueStarts, isEmpty);
      expect(finished, isEmpty);
    });

    testWidgets('another session while launching drops the late answer and '
        'starts over', (tester) async {
      await confirmAndBind(tester);
      final next = continuing();
      await tester.pumpWidget(flow(ports: next));
      fake.continueStartReplies.single.complete();
      await tester.pump();

      expect(finished, isEmpty);
      expect(next.reads, hasLength(1), reason: 'the flow starts over');
      expect(next.continueStarts, isEmpty);
    });

    testWidgets('another account while launching drops the late answer', (
      tester,
    ) async {
      await confirmAndBind(tester);
      await tester.pumpWidget(flow(scope: _bea));
      fake.continueStartReplies.single.completeError(StateError('later'));
      await tester.pump();

      expect(finished, isEmpty);
      expect(_notStarted, findsNothing);
      expect(fake.reads, hasLength(2), reason: 'read again for the new scope');
    });
  });
}
