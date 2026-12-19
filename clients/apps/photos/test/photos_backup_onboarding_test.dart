// The permission and setup flow around the setup form (mobile-apps 17.1). Every port is a fake:
// no library is read, nothing is registered, uploaded or scanned.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/library_source.dart' show LibraryAccess;
import 'package:photos/photos_backup_onboarding.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/onboarding_ports.dart';

const _alex = AccountScope(server: 'https://home.example', account: 'alex');
const _bea = AccountScope(server: 'https://second.example', account: 'bea');

final _allow = find.byKey(const ValueKey('photos-backup-onboarding-allow'));
final _settings = find.byKey(
  const ValueKey('photos-backup-onboarding-settings'),
);
final _again = find.byKey(
  const ValueKey('photos-backup-onboarding-check-again'),
);
final _retry = find.byKey(const ValueKey('photos-backup-onboarding-retry'));
final _skip = find.byKey(const ValueKey('photos-backup-onboarding-skip'));
final _formSkip = find.byKey(const ValueKey('photos-backup-setup-skip'));
final _submit = find.byKey(const ValueKey('photos-backup-setup-submit'));

void main() {
  late FakePorts fake;
  late List<BackupOnboardingOutcome> finished;

  setUp(() {
    fake = FakePorts();
    finished = [];
  });

  Widget flow([AccountScope scope = _alex]) => MaterialApp(
    theme: StubeTheme.light(),
    home: Scaffold(
      body: PhotosBackupOnboarding(
        scope: scope,
        ports: fake.ports,
        onFinished: finished.add,
        now: () => DateTime(2026, 12, 19, 14),
      ),
    ),
  );

  void tall(WidgetTester tester) {
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
  }

  /// Shows the flow and answers its first read with [first].
  Future<void> open(
    WidgetTester tester,
    LibraryAccess first, {
    bool location = true,
    int? selected,
  }) async {
    tall(tester);
    await tester.pumpWidget(flow());
    fake.reads.last.complete(
      access(first, location: location, selected: selected),
    );
    await tester.pump();
  }

  group('reading access', () {
    testWidgets('looks, never prompts, counts or registers on the way in', (
      tester,
    ) async {
      tall(tester);
      await tester.pumpWidget(flow());

      expect(fake.calls, ['read']);
      expect(find.byType(StubeLoading), findsOneWidget);
      fake.reads.single.complete(access(LibraryAccess.notDetermined));
      await tester.pump();

      expect(fake.calls, ['read'], reason: 'no request, count or register yet');
    });

    testWidgets('a failed read says so and can be retried or skipped', (
      tester,
    ) async {
      tall(tester);
      await tester.pumpWidget(flow());
      fake.reads.single.completeError(StateError('no'));
      await tester.pump();

      expect(
        find.text('Access to your photos could not be checked.'),
        findsOne,
      );
      await tester.tap(_retry);
      await tester.pump();
      expect(fake.reads, hasLength(2));
      fake.reads.last.complete(access(LibraryAccess.full));
      await tester.pump();
      expect(find.byKey(const ValueKey('photos-backup-setup-name')), findsOne);
    });
  });

  group('asking for access', () {
    testWidgets('explains first and asks only when the person agrees, once', (
      tester,
    ) async {
      await open(tester, LibraryAccess.notDetermined);

      expect(find.textContaining('Stube reads your photos'), findsOneWidget);
      expect(fake.requests, isEmpty);
      await tester.tap(_allow);
      await tester.pump();
      await tester.tap(_allow, warnIfMissed: false);
      await tester.pump();

      expect(fake.requests, hasLength(1));
      expect(tester.widget<FilledButton>(_allow).onPressed, isNull);
      expect(tester.widget<TextButton>(_skip).onPressed, isNull);
    });

    testWidgets(
      'granting everything shows the form and counts for the account',
      (tester) async {
        await open(tester, LibraryAccess.notDetermined);
        await tester.tap(_allow);
        await tester.pump();

        fake.requests.single.complete(access(LibraryAccess.full));
        await tester.pump();

        expect(
          find.byKey(const ValueKey('photos-backup-setup-name')),
          findsOne,
        );
        expect(fake.counts.single.scope, _alex);
        expect(fake.calls, ['read', 'request', 'count']);
      },
    );

    testWidgets('a refusal leads to the settings link and no count', (
      tester,
    ) async {
      await open(tester, LibraryAccess.notDetermined);
      await tester.tap(_allow);
      await tester.pump();

      fake.requests.single.complete(access(LibraryAccess.denied));
      await tester.pump();

      expect(_settings, findsOneWidget);
      expect(fake.counts, isEmpty);
    });
  });

  group('denied and restricted', () {
    testWidgets('denied says so and links to the settings', (tester) async {
      await open(tester, LibraryAccess.denied);

      expect(
        find.text(
          'Access to photos and videos is off, so they cannot be backed up.',
        ),
        findsOneWidget,
      );
      await tester.tap(_settings);
      expect(fake.settingsOpened, 1);
      expect(
        find.byKey(const ValueKey('photos-backup-setup-name')),
        findsNothing,
      );
      expect(fake.calls, ['read', 'settings']);
    });

    testWidgets('checking again after the settings reads the access again', (
      tester,
    ) async {
      await open(tester, LibraryAccess.denied);

      await tester.tap(_again);
      await tester.pump();
      expect(fake.reads, hasLength(2));
      fake.reads.last.complete(access(LibraryAccess.full));
      await tester.pump();

      expect(find.byKey(const ValueKey('photos-backup-setup-name')), findsOne);
    });

    testWidgets('a device policy has no settings link, only the words', (
      tester,
    ) async {
      await open(tester, LibraryAccess.restricted);

      expect(find.textContaining('device policy blocks access'), findsOne);
      expect(_settings, findsNothing);
      expect(_again, findsOneWidget);
    });
  });

  group('limited access', () {
    testWidgets(
      'says only the selected items are backed up and still sets up',
      (tester) async {
        await open(tester, LibraryAccess.limited, selected: 12);

        expect(
          find.textContaining('only the 12 selected items'),
          findsOneWidget,
        );
        fake.countReplies.single.complete(12);
        await tester.pump();
        await tester.tap(_submit);
        await tester.pump();
        fake.registerReplies.single.complete();
        await tester.pump();

        expect(fake.registrations.single.access.selectedOnly, isTrue);
      },
    );

    testWidgets('a missing location grant is said, with the form still there', (
      tester,
    ) async {
      await open(tester, LibraryAccess.full, location: false);

      expect(find.textContaining('wait until you allow access'), findsOne);
      expect(find.byKey(const ValueKey('photos-backup-setup-name')), findsOne);
    });
  });

  group('setting up', () {
    testWidgets('registers once, then starts the run, then finishes', (
      tester,
    ) async {
      await open(tester, LibraryAccess.full);
      await tester.tap(_submit);
      await tester.pump();

      expect(fake.calls.sublist(fake.calls.length - 1), ['register']);
      expect(fake.registrations.single.scope, _alex);
      expect(fake.registrations.single.choice.deviceName, 'Pixel 8');
      expect(fake.starts, isEmpty, reason: 'not before it is registered');
      fake.registerReplies.single.complete();
      await tester.pump();
      expect(fake.starts, hasLength(1));
      expect(finished, isEmpty, reason: 'not before the run started');
      fake.startReplies.single.complete();
      await tester.pump();

      expect(finished, [BackupOnboardingOutcome.setUp]);
    });

    testWidgets('a failed start is retried without registering again', (
      tester,
    ) async {
      await open(tester, LibraryAccess.full);
      await tester.tap(_submit);
      await tester.pump();
      fake.registerReplies.single.complete();
      await tester.pump();

      fake.startReplies.single.completeError(StateError('no'));
      await tester.pump();
      expect(find.textContaining('could not be set up'), findsOneWidget);
      await tester.tap(_submit);
      await tester.pump();
      fake.startReplies.last.complete();
      await tester.pump();

      expect(fake.registrations, hasLength(1));
      expect(fake.starts, hasLength(2));
      expect(finished, [BackupOnboardingOutcome.setUp]);
    });

    testWidgets('a failed registration starts nothing and can be tried again', (
      tester,
    ) async {
      await open(tester, LibraryAccess.full);
      await tester.tap(_submit);
      await tester.pump();

      fake.registerReplies.single.completeError(StateError('no'));
      await tester.pump();

      expect(fake.starts, isEmpty);
      expect(finished, isEmpty);
      await tester.tap(_submit);
      await tester.pump();
      expect(fake.registrations, hasLength(2));
    });
  });

  group('skipping', () {
    for (final (label, media) in [
      ('before being asked', LibraryAccess.notDetermined),
      ('when denied', LibraryAccess.denied),
      ('when restricted', LibraryAccess.restricted),
    ]) {
      testWidgets('$label calls nothing', (tester) async {
        await open(tester, media);

        await tester.tap(_skip);

        expect(finished, [BackupOnboardingOutcome.skipped]);
        expect(fake.calls, ['read']);
      });
    }

    testWidgets('from the form calls no register, start or request', (
      tester,
    ) async {
      await open(tester, LibraryAccess.full);

      await tester.tap(_formSkip);

      expect(finished, [BackupOnboardingOutcome.skipped]);
      expect(fake.registrations, isEmpty);
      expect(fake.starts, isEmpty);
      expect(fake.requests, isEmpty);
    });

    testWidgets('while the read is still under way', (tester) async {
      tall(tester);
      await tester.pumpWidget(flow());

      expect(_skip, findsNothing, reason: 'nothing to choose yet');
      expect(finished, isEmpty);
    });
  });

  group('after an account change', () {
    testWidgets('a late read of the previous account is ignored', (
      tester,
    ) async {
      tall(tester);
      await tester.pumpWidget(flow());
      await tester.pumpWidget(flow(_bea));

      expect(fake.reads, hasLength(2));
      expect(fake.readScopes.last, _bea);
      fake.reads.first.complete(access(LibraryAccess.full)); // Alex, late
      await tester.pump();
      expect(find.byType(StubeLoading), findsOneWidget);
      expect(fake.counts, isEmpty);

      fake.reads.last.complete(access(LibraryAccess.denied));
      await tester.pump();
      expect(_settings, findsOneWidget);
    });

    testWidgets('a late permission answer of the previous account is ignored', (
      tester,
    ) async {
      await open(tester, LibraryAccess.notDetermined);
      await tester.tap(_allow);
      await tester.pump();

      await tester.pumpWidget(flow(_bea));
      fake.requests.single.complete(access(LibraryAccess.full)); // Alex, late
      await tester.pump();

      expect(find.byType(StubeLoading), findsOneWidget);
      expect(fake.counts, isEmpty);
      fake.reads.last.complete(access(LibraryAccess.notDetermined));
      await tester.pump();
      expect(_allow, findsOneWidget);
      expect(tester.widget<FilledButton>(_allow).onPressed, isNotNull);
    });

    testWidgets('counts of the new account are asked for it, not for the old', (
      tester,
    ) async {
      await open(tester, LibraryAccess.full);
      expect(fake.counts.single.scope, _alex);

      await tester.pumpWidget(flow(_bea));
      fake.reads.last.complete(access(LibraryAccess.full));
      await tester.pump();

      expect(fake.counts.last.scope, _bea);
      fake.countReplies.first.complete(99); // Alex, late
      await tester.pump();
      expect(find.textContaining('99'), findsNothing);
    });

    testWidgets('a registration answered after the switch starts no run', (
      tester,
    ) async {
      await open(tester, LibraryAccess.full);
      await tester.tap(_submit);
      await tester.pump();

      await tester.pumpWidget(flow(_bea));
      fake.registerReplies.single.complete(); // Alex, late
      await tester.pump();

      expect(fake.starts, isEmpty);
      expect(finished, isEmpty);
    });

    testWidgets('a run started for the previous account finishes nothing', (
      tester,
    ) async {
      await open(tester, LibraryAccess.full);
      await tester.tap(_submit);
      await tester.pump();
      fake.registerReplies.single.complete();
      await tester.pump();

      await tester.pumpWidget(flow(_bea));
      fake.startReplies.single.complete(); // Alex, late
      await tester.pump();

      expect(finished, isEmpty);
    });

    testWidgets('the new account is registered on its own, not on the old '
        'account’s registration', (tester) async {
      await open(tester, LibraryAccess.full);
      await tester.tap(_submit);
      await tester.pump();
      fake.registerReplies.single.complete();
      await tester.pump();
      fake.startReplies.single.completeError(StateError('no'));
      await tester.pump();

      await tester.pumpWidget(flow(_bea));
      fake.reads.last.complete(access(LibraryAccess.full));
      await tester.pump();
      await tester.tap(_submit);
      await tester.pump();

      expect(fake.registrations, hasLength(2));
      expect(fake.registrations.last.scope, _bea);
    });
  });

  testWidgets('a small screen at a large text size keeps every step usable', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(320, 480);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MediaQuery(
        data: const MediaQueryData(
          size: Size(320, 480),
          textScaler: TextScaler.linear(2),
        ),
        child: flow(),
      ),
    );
    fake.reads.single.complete(access(LibraryAccess.denied));
    await tester.pump();

    expect(tester.takeException(), isNull);
    final screen = tester.getRect(find.byType(Scaffold));
    for (final button in [_settings, _again, _skip]) {
      expect(screen.contains(tester.getCenter(button)), isTrue);
    }
  });
}
