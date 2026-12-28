// "Continue backup of <device>" inside the onboarding flow (mobile-apps 17.2): the existing-folder
// choice sits between the access and the setup form, the form then shows the chosen folder's
// name and keeps the policy and start day, and the Continue goes through its own port. Every port
// is a fake; nothing is registered, bound, read or uploaded.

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
const _pixel = ExistingDeviceFolder(
  id: 'stube:files:folder:00000000-0000-4000-8000-000000000002',
  name: 'Pixel 6',
);

final _continueAnna = find.byKey(
  ValueKey('photos-existing-folder-continue-${_anna.id}'),
);
final _continuePixel = find.byKey(
  ValueKey('photos-existing-folder-continue-${_pixel.id}'),
);
final _asNew = find.byKey(const ValueKey('photos-existing-folder-new'));
final _choiceSkip = find.byKey(const ValueKey('photos-existing-folder-skip'));
final _name = find.byKey(const ValueKey('photos-backup-setup-name'));
final _submit = find.byKey(const ValueKey('photos-backup-setup-submit'));
final _back = find.byKey(const ValueKey('photos-backup-setup-back'));
final _fromToday = find.byKey(const ValueKey('photos-backup-setup-from-today'));
final _failed = find.textContaining('could not be set up');
final _gone = find.textContaining('That folder changed');

void main() {
  late FakePorts fake;
  late List<BackupOnboardingOutcome> finished;
  var clock = DateTime(2026, 12, 19, 14);

  setUp(() {
    clock = DateTime(2026, 12, 19, 14);
    fake = FakePorts()..withContinuing = true;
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

  /// Opens the flow with full access and shows the choice with [folders].
  Future<void> openChoice(
    WidgetTester tester, {
    List<ExistingDeviceFolder> folders = const [_anna, _pixel],
  }) async {
    tall(tester);
    await tester.pumpWidget(flow());
    fake.reads.last.complete(access(LibraryAccess.full));
    await tester.pump();
    fake.finds.last.complete(DeviceFoldersFound(folders));
    await tester.pump();
  }

  /// Chooses [folder] and shows its form.
  Future<void> openContinueForm(WidgetTester tester, [Finder? pick]) async {
    await openChoice(tester);
    await tester.tap(pick ?? _continueAnna);
    await tester.pump();
  }

  group('the choice', () {
    testWidgets('comes after the access and before the form, and does nothing '
        'but look', (tester) async {
      tall(tester);
      await tester.pumpWidget(flow());
      expect(fake.calls, ['read']);
      fake.reads.single.complete(access(LibraryAccess.full));
      await tester.pump();

      expect(fake.calls, ['read', 'find']);
      expect(fake.findScopes, [_alex]);
      expect(_name, findsNothing, reason: 'no form yet');
      expect(find.text('Continue backup of ${_anna.name}'), findsNothing);
      fake.finds.single.complete(const DeviceFoldersFound([_anna, _pixel]));
      await tester.pump();

      expect(_continueAnna, findsOneWidget);
      expect(_continuePixel, findsOneWidget);
      expect(fake.calls, [
        'read',
        'find',
      ], reason: 'nothing counted, registered, prepared or started');
    });

    testWidgets('is not shown when no Continue is composed', (tester) async {
      fake = FakePorts();
      tall(tester);
      await tester.pumpWidget(flow());
      fake.reads.single.complete(access(LibraryAccess.full));
      await tester.pump();

      expect(_name, findsOneWidget);
      expect(fake.calls, ['read', 'count']);
    });

    testWidgets('skipping leaves with nothing done', (tester) async {
      await openChoice(tester);
      await tester.tap(_choiceSkip);
      await tester.pump();

      expect(finished, [BackupOnboardingOutcome.skipped]);
      expect(fake.calls, ['read', 'find']);
    });
  });

  group('as new', () {
    testWidgets('shows the ordinary form and registers a new device, never a '
        'candidate', (tester) async {
      await openChoice(tester);
      await tester.tap(_asNew);
      await tester.pump();

      expect(_name, findsOneWidget);
      expect(_back, findsNothing, reason: 'there is nothing to go back from');
      await tester.tap(_submit);
      await tester.pump();

      expect(fake.registrations.single.choice.deviceName, 'Pixel 8');
      expect(fake.prepares, isEmpty);
    });

    testWidgets('a candidate of the same name as the device is not adopted', (
      tester,
    ) async {
      fake.deviceName = _anna.name;
      await openChoice(tester);
      await tester.tap(_asNew);
      await tester.pump();
      await tester.tap(_submit);
      await tester.pump();

      expect(fake.prepares, isEmpty);
      expect(
        fake.registrations.single.choice.deviceName,
        '${_anna.name} 2',
        reason: 'the name of an earlier folder is not suggested again',
      );
    });

    testWidgets('skipping from the form after "new" registers nothing', (
      tester,
    ) async {
      await openChoice(tester);
      await tester.tap(_asNew);
      await tester.pump();
      await tester.tap(find.byKey(const ValueKey('photos-backup-setup-skip')));
      await tester.pump();

      expect(finished, [BackupOnboardingOutcome.skipped]);
      expect(fake.registrations, isEmpty);
      expect(fake.prepares, isEmpty);
    });
  });

  group('a chosen folder', () {
    testWidgets('fixes the name: no field, the folder is said', (tester) async {
      await openContinueForm(tester);

      expect(_name, findsNothing);
      expect(find.text(_anna.name), findsWidgets);
      expect(find.text('Photos/${_anna.name}'), findsOneWidget);
      expect(_submit, findsOneWidget);
    });

    testWidgets('keeps the policy and the start day the person set', (
      tester,
    ) async {
      await openContinueForm(tester);
      await tester.tap(find.text('Wi-Fi and mobile data for photos'));
      await tester.pump();
      await tester.tap(_fromToday);
      await tester.pump();
      await tester.tap(_submit);
      await tester.pump();

      final sent = fake.prepares.single;
      expect(sent.scope, _alex);
      expect(sent.folder.id, _anna.id);
      expect(sent.folder.name, _anna.name);
      expect(sent.choice.deviceName, _anna.name);
      expect(sent.choice.policy.cellular, CellularUse.photos);
      expect(sent.choice.since, DateTime(2026, 12, 19));
      expect(fake.registrations, isEmpty, reason: 'not a new device');
      expect(fake.starts, isEmpty);
    });

    testWidgets('carries the choice to keep backing up automatically', (
      tester,
    ) async {
      fake.automaticPhone = 'iPhone';
      await openContinueForm(tester);
      await tester.tap(
        find.descendant(
          of: find.byKey(const ValueKey('photos-backup-setup-automatic')),
          matching: find.byType(Switch),
        ),
      );
      await tester.pump();
      await tester.tap(_submit);
      await tester.pump();

      expect(fake.prepares.single.choice.automatic, isFalse);
    });

    testWidgets('is the one that was pressed, not the first or a name', (
      tester,
    ) async {
      await openContinueForm(tester, _continuePixel);
      await tester.tap(_submit);
      await tester.pump();

      expect(fake.prepares.single.folder.id, _pixel.id);
    });

    testWidgets('finishes as pending and starts no backup', (tester) async {
      await openContinueForm(tester);
      await tester.tap(_submit);
      await tester.pump();
      expect(finished, isEmpty, reason: 'not before the port answered');
      fake.prepareReplies.single.complete();
      await tester.pump();

      expect(finished, [BackupOnboardingOutcome.continuePending]);
      expect(fake.starts, isEmpty);
      expect(fake.registrations, isEmpty);
    });

    testWidgets('going back asks again and selects nothing', (tester) async {
      await openContinueForm(tester);
      await tester.tap(_back);
      await tester.pump();

      expect(fake.finds, hasLength(2), reason: 'a new look');
      expect(_name, findsNothing);
      expect(fake.prepares, isEmpty);
      fake.finds.last.complete(const DeviceFoldersFound([_anna, _pixel]));
      await tester.pump();
      expect(_continueAnna, findsOneWidget);
    });
  });

  group('a Continue that fails', () {
    testWidgets('can be tried again with the same folder and never registers', (
      tester,
    ) async {
      await openContinueForm(tester);
      await tester.tap(_submit);
      await tester.pump();
      fake.prepareReplies.single.completeError(StateError('later'));
      await tester.pump();

      expect(_failed, findsOneWidget);
      expect(finished, isEmpty);
      await tester.tap(_submit);
      await tester.pump();

      expect(fake.prepares, hasLength(2));
      expect(fake.prepares.last.folder.id, _anna.id);
      expect(fake.registrations, isEmpty);
      expect(fake.starts, isEmpty);
      fake.prepareReplies.last.complete();
      await tester.pump();
      expect(finished, [BackupOnboardingOutcome.continuePending]);
    });

    testWidgets('a folder that is gone sends the person back to choose, with '
        'no target kept and nothing started', (tester) async {
      await openContinueForm(tester);
      await tester.tap(_submit);
      await tester.pump();
      fake.prepareReplies.single.completeError(
        const OnboardingContinueFolderGone(),
      );
      await tester.pump();

      expect(_gone, findsOneWidget);
      expect(finished, isEmpty);
      expect(fake.finds, hasLength(2), reason: 'it looks again');
      expect(_name, findsNothing);
      fake.finds.last.complete(const DeviceFoldersFound([_pixel]));
      await tester.pump();
      expect(_continueAnna, findsNothing, reason: 'the folder is not offered');
      expect(fake.prepares, hasLength(1), reason: 'nothing tried on its own');
      expect(fake.registrations, isEmpty);
      expect(fake.starts, isEmpty);
    });

    testWidgets('after that, "new" is still the person\'s own choice', (
      tester,
    ) async {
      await openContinueForm(tester);
      await tester.tap(_submit);
      await tester.pump();
      fake.prepareReplies.single.completeError(
        const OnboardingContinueFolderGone(),
      );
      await tester.pump();
      fake.finds.last.complete(const DeviceFoldersFound([]));
      await tester.pump();

      expect(fake.registrations, isEmpty);
      await tester.tap(_asNew);
      await tester.pump();
      expect(_name, findsOneWidget);
    });

    testWidgets('a folder that cannot be continued while the setup is kept '
        'says so, offers no other folder, and retries the same one', (
      tester,
    ) async {
      await openContinueForm(tester);
      await tester.tap(_submit);
      await tester.pump();
      fake.prepareReplies.single.completeError(
        const OnboardingContinuePinned(),
      );
      await tester.pump();

      expect(find.textContaining('setup is saved'), findsOneWidget);
      expect(find.textContaining('nothing was set up'), findsNothing);
      expect(_back, findsNothing, reason: 'the retry is pinned to this folder');
      expect(find.text('Photos/${_anna.name}'), findsOneWidget);
      expect(fake.finds, hasLength(1), reason: 'no new look, no other folder');
      await tester.tap(_submit);
      await tester.pump();

      expect(fake.prepares, hasLength(2));
      expect(fake.prepares.last.folder.id, _anna.id);
      fake.prepareReplies.last.complete();
      await tester.pump();
      expect(finished, [BackupOnboardingOutcome.continuePending]);
    });

    testWidgets('access that grew shows the form again for the same folder', (
      tester,
    ) async {
      await openContinueForm(tester);
      await tester.tap(_submit);
      await tester.pump();
      fake.prepareReplies.single.completeError(
        OnboardingAccessBroadened(access(LibraryAccess.full)),
      );
      await tester.pump();

      expect(
        find.textContaining('changed while you were setting up'),
        findsOneWidget,
      );
      expect(_name, findsNothing, reason: 'still the chosen folder');
      expect(find.text('Photos/${_anna.name}'), findsOneWidget);
      await tester.tap(_submit);
      await tester.pump();
      expect(fake.prepares, hasLength(2));
      expect(fake.prepares.last.folder.id, _anna.id);
      expect(fake.starts, isEmpty);
    });
  });

  group('what the person chose is kept for the same folder', () {
    Future<void> chooseNonDefaults(WidgetTester tester) async {
      await tester.tap(find.text('Wi-Fi and mobile data for photos'));
      await tester.pump();
      await tester.tap(find.text('Include videos'));
      await tester.pump();
      await tester.tap(find.text('Only while charging'));
      await tester.pump();
      await tester.tap(_fromToday);
      await tester.pump();
    }

    void expectChosen(BackupContinueSubmission sent) {
      expect(sent.choice.policy.cellular, CellularUse.photos);
      expect(sent.choice.policy.includeVideos, isFalse);
      expect(sent.choice.policy.onlyWhileCharging, isTrue);
      expect(sent.choice.policy.pauseOnBatterySaver, isTrue);
      expect(sent.choice.since, DateTime(2026, 12, 19));
    }

    testWidgets('a kept setup, then broadened access, shows the chosen values '
        'again, offers no way back and reconfirms the same folder', (
      tester,
    ) async {
      await openContinueForm(tester);
      await chooseNonDefaults(tester);
      await tester.tap(_submit);
      await tester.pump();
      fake.prepareReplies.last.completeError(const OnboardingContinuePinned());
      await tester.pump();
      expect(_back, findsNothing);

      // The saved setup is retried; the access grew meanwhile.
      await tester.tap(_submit);
      await tester.pump();
      expectChosen(fake.prepares.last);
      fake.prepareReplies.last.completeError(
        OnboardingAccessBroadened(access(LibraryAccess.full)),
      );
      await tester.pump();

      expect(
        find.textContaining('changed while you were setting up'),
        findsOneWidget,
      );
      expect(_back, findsNothing, reason: 'the setup is still kept');
      expect(_name, findsNothing);
      expect(find.text('Photos/${_anna.name}'), findsOneWidget);
      expect(fake.finds, hasLength(1), reason: 'no redirect to the choice');
      final sentBefore = fake.prepares.length;
      await tester.tap(_submit);
      await tester.pump();

      expect(fake.prepares, hasLength(sentBefore + 1), reason: 'explicit');
      expect(fake.prepares.last.folder.id, _anna.id);
      expectChosen(fake.prepares.last);
      expect(fake.prepares.last.access.media, LibraryAccess.full);
      expect(fake.starts, isEmpty);
    });

    testWidgets('the kept setup alone shows the chosen values on the retry', (
      tester,
    ) async {
      await openContinueForm(tester);
      await chooseNonDefaults(tester);
      await tester.tap(_submit);
      await tester.pump();
      fake.prepareReplies.single.completeError(
        const OnboardingContinuePinned(),
      );
      await tester.pump();
      await tester.tap(_submit);
      await tester.pump();

      expect(fake.prepares, hasLength(2));
      expectChosen(fake.prepares.last);
    });

    testWidgets('broadened access before anything was saved keeps the values '
        'and the way back', (tester) async {
      await openContinueForm(tester);
      await chooseNonDefaults(tester);
      await tester.tap(_submit);
      await tester.pump();
      fake.prepareReplies.single.completeError(
        OnboardingAccessBroadened(access(LibraryAccess.full)),
      );
      await tester.pump();

      expect(_back, findsOneWidget, reason: 'nothing was saved');
      await tester.tap(_submit);
      await tester.pump();
      expectChosen(fake.prepares.last);
    });

    testWidgets('the start day is the one chosen, not a later today', (
      tester,
    ) async {
      await openContinueForm(tester);
      await tester.tap(_fromToday);
      await tester.pump();
      await tester.tap(_submit);
      await tester.pump();
      expect(fake.prepares.single.choice.since, DateTime(2026, 12, 19));
      clock = DateTime(2026, 12, 20, 9);
      fake.prepareReplies.single.completeError(
        const OnboardingContinuePinned(),
      );
      await tester.pump();

      expect(find.textContaining('From 19 Dec 2026'), findsOneWidget);
      await tester.tap(_submit);
      await tester.pump();
      expect(fake.prepares.last.choice.since, DateTime(2026, 12, 19));
    });

    testWidgets('another session does not carry the values over', (
      tester,
    ) async {
      await openContinueForm(tester);
      await chooseNonDefaults(tester);
      await tester.tap(_submit);
      await tester.pump();
      fake.prepareReplies.single.completeError(
        const OnboardingContinuePinned(),
      );
      await tester.pump();

      final other = FakePorts()
        ..withContinuing = true
        ..continueSession = Object();
      await tester.pumpWidget(flow(ports: other));
      other.reads.single.complete(access(LibraryAccess.full));
      await tester.pump();
      other.finds.single.complete(const DeviceFoldersFound([_anna]));
      await tester.pump();
      await tester.tap(_continueAnna);
      await tester.pump();

      expect(_back, findsOneWidget, reason: 'a fresh form, not pinned');
      await tester.tap(_submit);
      await tester.pump();
      final sent = other.prepares.single;
      expect(sent.choice.policy.cellular, CellularUse.never);
      expect(sent.choice.policy.includeVideos, isTrue);
      expect(sent.choice.policy.onlyWhileCharging, isFalse);
      expect(sent.choice.since, isNull, reason: 'the default again');
    });
  });

  group('a chosen start', () {
    Future<void> press(WidgetTester tester, Finder finder) async {
      await tester.tap(finder);
      await tester.pump();
    }

    testWidgets('is kept through "Choose another backup"', (tester) async {
      await openContinueForm(tester);
      await press(tester, _fromToday);
      await press(tester, _back);
      fake.finds.last.complete(const DeviceFoldersFound([_anna, _pixel]));
      await tester.pump();
      await press(tester, _continueAnna);
      await press(tester, _submit);

      expect(fake.prepares.single.choice.since, DateTime(2026, 12, 19));
    });

    testWidgets('of a new device is kept when the access grew', (tester) async {
      await openChoice(tester);
      await press(tester, _asNew);
      await press(tester, _fromToday);
      await press(tester, _submit);
      fake.registerReplies.single.completeError(
        OnboardingAccessBroadened(access(LibraryAccess.full)),
      );
      await tester.pump();
      await press(tester, _submit);

      expect(fake.registrations.last.choice.since, DateTime(2026, 12, 19));
    });
  });

  group('the account or session changes', () {
    testWidgets('another account starts over and drops a late answer', (
      tester,
    ) async {
      await openContinueForm(tester);
      await tester.tap(_submit);
      await tester.pump();

      await tester.pumpWidget(flow(scope: _bea));
      fake.prepareReplies.single.complete();
      await tester.pump();

      expect(
        finished,
        isEmpty,
        reason: 'the late answer is not this account\'s',
      );
      expect(fake.reads, hasLength(2));
      fake.reads.last.complete(access(LibraryAccess.full));
      await tester.pump();
      expect(fake.findScopes.last, _bea);
      expect(_name, findsNothing, reason: 'the choice is asked again');
      expect(fake.starts, isEmpty);
    });

    testWidgets('another session drops the chosen folder and asks again', (
      tester,
    ) async {
      await openContinueForm(tester);
      final other = FakePorts()
        ..withContinuing = true
        ..continueSession = Object();

      await tester.pumpWidget(flow(ports: other));
      other.reads.single.complete(access(LibraryAccess.full));
      await tester.pump();

      expect(other.finds, hasLength(1));
      expect(_name, findsNothing);
      expect(other.prepares, isEmpty);
      expect(fake.prepares, isEmpty);
    });

    testWidgets('a late answer after the session changed finishes nothing', (
      tester,
    ) async {
      await openContinueForm(tester);
      await tester.tap(_submit);
      await tester.pump();
      final other = FakePorts()
        ..withContinuing = true
        ..continueSession = Object();

      await tester.pumpWidget(flow(ports: other));
      fake.prepareReplies.single.complete();
      await tester.pump();

      expect(finished, isEmpty);
      expect(other.prepares, isEmpty);
    });
  });
}
