// The permission and setup flow around the setup form (mobile-apps 17.1). Every port is a fake:
// no library is read, nothing is registered, uploaded or scanned.

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/library_source.dart'
    show LibraryAccess, LibraryAlbum;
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
final _startAgain = find.byKey(
  const ValueKey('photos-backup-onboarding-start-again'),
);
final _leave = find.byKey(const ValueKey('photos-backup-onboarding-leave'));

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

  /// Registers the first submission and fails its first start.
  Future<void> failFirstStart(WidgetTester tester) async {
    await open(tester, LibraryAccess.full);
    await tester.tap(_submit);
    await tester.pump();
    fake.registerReplies.single.complete();
    await tester.pump();
    fake.startReplies.single.completeError(StateError('no'));
    await tester.pump();
  }

  testWidgets('the picked albums reach the registration', (tester) async {
    fake.albums = const [LibraryAlbum(id: 'camera', name: 'Camera', count: 2)];
    await open(tester, LibraryAccess.full);

    await tester.tap(find.text('Selected albums'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Camera'));
    await tester.pump();
    await tester.tap(_submit);
    await tester.pump();

    expect(fake.registrations.single.choice.albums, {'camera'});
  });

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
        find.text('Access to your photos and videos could not be checked.'),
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
    testWidgets(
      'Android says what refusing the location means',
      (tester) async {
        await open(tester, LibraryAccess.notDetermined);

        for (final words in [
          'where photos were taken. Please allow it',
          'only your videos are backed up and your photos wait',
        ]) {
          expect(
            find.textContaining(words),
            defaultTargetPlatform == TargetPlatform.android
                ? findsOneWidget
                : findsNothing,
          );
        }
      },
      variant: const TargetPlatformVariant({
        TargetPlatform.android,
        TargetPlatform.iOS,
      }),
    );

    testWidgets(
      'access_choices_are_three_rows_before_the_system_question',
      (tester) async {
        await open(tester, LibraryAccess.notDetermined);
        final handle = tester.ensureSemantics();

        for (final (title, line) in [
          (
            'All photos',
            'All your photos and videos can be backed up, new ones too.',
          ),
          ('Selected photos', 'Only the ones you choose are backed up.'),
          (
            'Don’t allow',
            'Nothing is backed up. You can allow access later in Settings.',
          ),
        ]) {
          expect(find.text(title), findsOneWidget);
          expect(find.text(line), findsOneWidget);
          // A screen reader hears the choice and what it means together.
          expect(tester.getSemantics(find.text(title)).label, '$title\n$line');
        }
        expect(
          find.text('Photo location'),
          defaultTargetPlatform == TargetPlatform.android
              ? findsOneWidget
              : findsNothing,
        );
        expect(fake.requests, isEmpty);
        handle.dispose();
      },
      variant: const TargetPlatformVariant({
        TargetPlatform.android,
        TargetPlatform.iOS,
      }),
    );

    testWidgets('explains first and asks only when the person agrees, once', (
      tester,
    ) async {
      await open(tester, LibraryAccess.notDetermined);

      expect(
        find.textContaining('Stube Photos reads your photos'),
        findsOneWidget,
      );
      expect(find.textContaining('never changes or deletes'), findsOneWidget);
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
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));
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
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

    testWidgets('settings that cannot be opened say so, with the way on', (
      tester,
    ) async {
      await open(tester, LibraryAccess.denied);
      fake.settingsFailure = StateError('no');

      await tester.tap(_settings);
      await tester.pump();

      expect(find.textContaining('could not be opened'), findsOneWidget);
      expect(_settings, findsOneWidget, reason: 'can be tried again');
      expect(
        _again,
        findsOneWidget,
        reason: 'or checked after opening them by hand',
      );
      expect(_skip, findsOneWidget);

      fake.settingsFailure = null;
      await tester.tap(_settings);
      await tester.pump();
      expect(fake.settingsOpened, 2);
      expect(find.textContaining('could not be opened'), findsNothing);
      expect(finished, isEmpty);
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

    testWidgets('a press while the settings open does nothing', (tester) async {
      await open(tester, LibraryAccess.denied);
      fake.holdSettings = true;

      await tester.tap(_settings);
      await tester.pump();
      await tester.tap(_settings, warnIfMissed: false);
      await tester.pump();

      expect(fake.settingsOpened, 1);
      expect(tester.widget<FilledButton>(_settings).onPressed, isNull);

      fake.settingsReplies.single.complete();
      await tester.pump();
      expect(tester.widget<FilledButton>(_settings).onPressed, isNotNull);
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

    testWidgets(
      'two presses before the screen rebuilds open the settings once',
      (tester) async {
        await open(tester, LibraryAccess.denied);
        fake.holdSettings = true;
        final press = tester.widget<FilledButton>(_settings).onPressed!;

        press();
        press();
        await tester.pump();

        expect(fake.settingsOpened, 1);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );

    testWidgets('checking again drops an earlier settings failure', (
      tester,
    ) async {
      await open(tester, LibraryAccess.denied);
      fake.settingsFailure = StateError('no');
      await tester.tap(_settings);
      await tester.pump();

      await tester.tap(_again);
      await tester.pump();
      fake.reads.last.complete(access(LibraryAccess.denied));
      await tester.pump();

      expect(find.textContaining('could not be opened'), findsNothing);
      expect(_settings, findsOneWidget);
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

    testWidgets('a failure answered after the account changed is dropped, '
        'and the new account can open its settings', (tester) async {
      await open(tester, LibraryAccess.denied);
      fake.holdSettings = true;
      await tester.tap(_settings);
      await tester.pump();

      await tester.pumpWidget(flow(_bea));
      fake.reads.last.complete(access(LibraryAccess.denied));
      await tester.pump();
      fake.settingsReplies.single.completeError(StateError('late')); // Alex
      await tester.pump();

      expect(find.textContaining('could not be opened'), findsNothing);
      expect(
        tester.widget<FilledButton>(_settings).onPressed,
        isNotNull,
        reason: 'the earlier press does not lock the new account',
      );
      await tester.tap(_settings);
      await tester.pump();
      expect(fake.settingsOpened, 2);
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

    testWidgets('settings opened after skipping change nothing', (
      tester,
    ) async {
      await open(tester, LibraryAccess.denied);
      fake.holdSettings = true;
      await tester.tap(_settings);
      await tester.pump();

      await tester.tap(_skip);
      fake.settingsReplies.single.completeError(StateError('late'));
      await tester.pump();

      expect(finished, [BackupOnboardingOutcome.skipped]);
      expect(find.textContaining('could not be opened'), findsNothing);
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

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
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

    testWidgets('a device policy has no settings link, only the words', (
      tester,
    ) async {
      await open(tester, LibraryAccess.restricted);

      expect(
        find.textContaining('Restrictions on your phone block access'),
        findsOne,
      );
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
          find.textContaining('12 selected photos and videos'),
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

    testWidgets(
      'a start that failed shows the registered state, not the form',
      (tester) async {
        await failFirstStart(tester);

        expect(_submit, findsNothing);
        expect(_formSkip, findsNothing);
        expect(
          _skip,
          findsNothing,
          reason: 'skipping implies nothing registered',
        );
        expect(find.byType(TextField), findsNothing, reason: 'nothing to edit');
        expect(
          find.textContaining('first backup did not start'),
          findsOneWidget,
        );
        expect(find.textContaining('Pixel 8'), findsOneWidget);
        expect(_startAgain, findsOneWidget);
        expect(_leave, findsOneWidget);
        expect(finished, isEmpty);
      },
    );

    testWidgets('the retry starts with the settings that were confirmed, '
        'registering nothing again', (tester) async {
      await failFirstStart(tester);

      await tester.tap(_startAgain);
      await tester.pump();
      fake.startReplies.last.complete();
      await tester.pump();

      expect(fake.registrations, hasLength(1));
      expect(fake.starts, hasLength(2));
      expect(fake.starts.last, same(fake.registrations.single));
      expect(finished, [BackupOnboardingOutcome.setUp]);
    });

    testWidgets('a retry under way cannot be repeated or left', (tester) async {
      await failFirstStart(tester);

      await tester.tap(_startAgain);
      await tester.pump();
      await tester.tap(_startAgain, warnIfMissed: false);
      await tester.tap(_leave, warnIfMissed: false);
      await tester.pump();

      expect(fake.starts, hasLength(2), reason: 'one retry, not two');
      expect(finished, isEmpty);
      expect(tester.widget<FilledButton>(_startAgain).onPressed, isNull);
    });

    testWidgets('a retry that fails again offers another', (tester) async {
      await failFirstStart(tester);

      await tester.tap(_startAgain);
      await tester.pump();
      fake.startReplies.last.completeError(StateError('still no'));
      await tester.pump();

      expect(find.textContaining('first backup did not start'), findsOneWidget);
      await tester.tap(_startAgain);
      await tester.pump();
      expect(fake.starts, hasLength(3));
      expect(fake.registrations, hasLength(1));
    });

    testWidgets('leaving says it was registered but not started, once', (
      tester,
    ) async {
      await failFirstStart(tester);

      await tester.tap(_leave);
      await tester.tap(_leave, warnIfMissed: false);
      await tester.pump();

      expect(finished, [BackupOnboardingOutcome.registeredNotStarted]);
      expect(fake.starts, hasLength(1));
    });

    testWidgets('a failed registration starts nothing and stays editable, '
        'the retry using what is in the form then', (tester) async {
      await open(tester, LibraryAccess.full);
      await tester.tap(_submit);
      await tester.pump();

      fake.registerReplies.single.completeError(StateError('no'));
      await tester.pump();

      expect(fake.starts, isEmpty);
      expect(finished, isEmpty);
      expect(_submit, findsOneWidget);
      await tester.enterText(find.byType(TextField).first, 'Kitchen tablet');
      await tester.tap(_submit);
      await tester.pump();
      expect(fake.registrations, hasLength(2));
      expect(fake.registrations.last.choice.deviceName, 'Kitchen tablet');
    });
  });

  group('access that grew while setting up', () {
    final nameField = find.byKey(const ValueKey('photos-backup-setup-name'));

    testWidgets('before registering: says so, starts the form over and '
        'registers nothing until it is confirmed again', (tester) async {
      await open(tester, LibraryAccess.limited);
      await tester.enterText(nameField, 'Kitchen tablet');
      await tester.tap(_submit);
      await tester.pump();
      expect(fake.registrations, hasLength(1));

      fake.registerReplies.single.completeError(
        OnboardingAccessBroadened(access(LibraryAccess.full)),
      );
      await tester.pump();

      expect(find.textContaining('changed'), findsOneWidget);
      expect(find.textContaining('all photos and videos'), findsOneWidget);
      expect(tester.widget<TextField>(nameField).controller!.text, 'Pixel 8');
      expect(fake.starts, isEmpty);
      expect(finished, isEmpty);
      expect(fake.counts, hasLength(2), reason: 'counted again, for the form');

      await tester.tap(_submit);
      await tester.pump();
      expect(fake.registrations, hasLength(2));
      expect(fake.registrations.last.access.media, LibraryAccess.full);
    });

    testWidgets('after registering: offers the start with the new access, '
        'once, and registers nothing again', (tester) async {
      await open(tester, LibraryAccess.limited);
      await tester.tap(_submit);
      await tester.pump();
      fake.registerReplies.single.complete();
      await tester.pump();

      fake.startReplies.single.completeError(
        OnboardingAccessBroadened(access(LibraryAccess.full)),
      );
      await tester.pump();

      expect(_submit, findsNothing);
      expect(_skip, findsNothing);
      expect(find.textContaining('all photos and videos'), findsOneWidget);
      expect(find.textContaining('Nothing is being backed up'), findsOneWidget);
      expect(finished, isEmpty);
      await tester.tap(_startAgain);
      await tester.pump();
      await tester.tap(_startAgain, warnIfMissed: false);
      fake.startReplies.last.complete();
      await tester.pump();

      expect(fake.registrations, hasLength(1));
      expect(fake.starts, hasLength(2));
      expect(fake.starts.last.access.media, LibraryAccess.full);
      expect(fake.starts.last.choice, same(fake.starts.first.choice));
      expect(fake.starts.last.scope, _alex);
      expect(finished, [BackupOnboardingOutcome.setUp]);
    });

    testWidgets('after registering, and not acknowledged: leaving is honest', (
      tester,
    ) async {
      await open(tester, LibraryAccess.limited);
      await tester.tap(_submit);
      await tester.pump();
      fake.registerReplies.single.complete();
      await tester.pump();
      fake.startReplies.single.completeError(
        OnboardingAccessBroadened(access(LibraryAccess.full)),
      );
      await tester.pump();

      await tester.tap(_leave);

      expect(finished, [BackupOnboardingOutcome.registeredNotStarted]);
      expect(fake.starts, hasLength(1), reason: 'never started with it');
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

  group('checking again', () {
    for (final (label, media, button) in [
      ('check again when denied', LibraryAccess.denied, _again),
      ('check again when restricted', LibraryAccess.restricted, _again),
    ]) {
      testWidgets('$label leaves the old prompt at once and reads once', (
        tester,
      ) async {
        await open(tester, media);

        await tester.tap(button);
        await tester.pump();

        expect(fake.reads, hasLength(2));
        expect(
          button,
          findsNothing,
          reason: 'no second press under a stale prompt',
        );
        expect(_settings, findsNothing);
        expect(_skip, findsNothing, reason: 'no skipping under a stale prompt');
        expect(find.textContaining('Checking access'), findsOneWidget);

        fake.reads.last.complete(access(LibraryAccess.full));
        await tester.pump();
        expect(_submit, findsOneWidget);
        expect(fake.reads, hasLength(2));
      }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));
    }

    testWidgets('try again after a failed read does the same', (tester) async {
      tall(tester);
      await tester.pumpWidget(flow());
      fake.reads.last.completeError(StateError('no'));
      await tester.pump();

      await tester.tap(_retry);
      await tester.pump();

      expect(fake.reads, hasLength(2));
      expect(_retry, findsNothing);
      expect(_skip, findsNothing);
      fake.reads.last.complete(access(LibraryAccess.notDetermined));
      await tester.pump();
      expect(_allow, findsOneWidget);
    });

    testWidgets('a held check cannot be asked for access meanwhile', (
      tester,
    ) async {
      await open(tester, LibraryAccess.denied);
      await tester.tap(_again);
      await tester.pump();

      expect(_allow, findsNothing);
      expect(fake.requests, isEmpty);
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

    testWidgets('a check answered after an account change is dropped', (
      tester,
    ) async {
      await open(tester, LibraryAccess.denied);
      await tester.tap(_again);
      await tester.pump();

      await tester.pumpWidget(flow(_bea));
      fake.reads[1].complete(access(LibraryAccess.full)); // Alex, late
      await tester.pump();
      expect(_submit, findsNothing);
      expect(find.textContaining('Checking access'), findsOneWidget);

      fake.reads.last.complete(access(LibraryAccess.denied));
      await tester.pump();
      expect(_settings, findsOneWidget);
      expect(fake.readScopes.last, _bea);
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));
  });

  group('one outcome', () {
    testWidgets('a second press of skip finishes nothing more', (tester) async {
      await open(tester, LibraryAccess.denied);

      await tester.tap(_skip);
      await tester.tap(_skip);

      expect(finished, [BackupOnboardingOutcome.skipped]);
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

    testWidgets('a late answer after skipping changes and finishes nothing', (
      tester,
    ) async {
      tall(tester);
      await tester.pumpWidget(flow());
      fake.reads.last.complete(access(LibraryAccess.denied));
      await tester.pump();
      await tester.tap(_again);
      await tester.pump();
      // Held read: no skip is offered, so the person waits or the answer lands.
      fake.reads.last.complete(access(LibraryAccess.notDetermined));
      await tester.pump();
      await tester.tap(_skip);
      await tester.tap(_allow, warnIfMissed: false);
      await tester.pump();

      expect(finished, [BackupOnboardingOutcome.skipped]);
      expect(fake.requests, isEmpty);
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

    testWidgets('a finished set-up is not followed by a skip', (tester) async {
      await open(tester, LibraryAccess.full);
      await tester.tap(_submit);
      await tester.pump();
      fake.registerReplies.single.complete();
      await tester.pump();
      fake.startReplies.single.complete();
      await tester.pump();
      // The page stays until its owner removes it; nothing on it can say anything else.
      expect(_formSkip, findsNothing);
      expect(_skip, findsNothing);
      expect(tester.widget<TextButton>(_leave).onPressed, isNull);

      expect(finished, [BackupOnboardingOutcome.setUp]);
    });

    testWidgets('the first start that is answered after leaving finishes '
        'nothing', (tester) async {
      await open(tester, LibraryAccess.full);
      await tester.tap(_submit);
      await tester.pump();
      fake.registerReplies.single.complete();
      await tester.pump();
      expect(_leave, findsOneWidget);
      expect(
        tester.widget<TextButton>(_leave).onPressed,
        isNull,
        reason: 'not while the first start is under way',
      );
      fake.startReplies.single.completeError(StateError('no'));
      await tester.pump();
      await tester.tap(_leave);
      await tester.pump();
      await tester.tap(_startAgain, warnIfMissed: false);

      expect(finished, [BackupOnboardingOutcome.registeredNotStarted]);
      expect(fake.starts, hasLength(1));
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
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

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

    testWidgets('a retry of the previous account answered after the switch '
        'finishes nothing, and the new account starts over', (tester) async {
      await failFirstStart(tester);
      await tester.tap(_startAgain);
      await tester.pump();

      await tester.pumpWidget(flow(_bea));
      fake.startReplies.last.complete(); // Alex, late
      await tester.pump();

      expect(finished, isEmpty);
      expect(_startAgain, findsNothing);
      expect(find.textContaining('Checking access'), findsOneWidget);
      fake.reads.last.complete(access(LibraryAccess.full));
      await tester.pump();
      expect(_submit, findsOneWidget, reason: 'Bea sets up from the form');
      expect(fake.starts, hasLength(2));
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
      await tester.ensureVisible(button);
      await tester.pump();
      expect(screen.contains(tester.getCenter(button)), isTrue);
    }
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));
}
