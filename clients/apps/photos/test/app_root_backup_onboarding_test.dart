// The backup step after a sign-in (mobile-apps 68): offered before the Library until it is answered,
// never to an account that was on the phone at app start or has a backup there.

import 'dart:convert';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/library_source.dart' show LibraryAccess;
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';

import 'support/app_fixture.dart';
import 'support/identity_fixture.dart';
import 'support/onboarding_ports.dart';

const _secondServer = 'https://second.example.org';
const _title = 'Back up your photos and videos';

void main() {
  late JsonWebKey key;
  late Phone phone;
  late FakeBrowser browser;
  late FakeServer server;
  late FakePorts fake;

  setUpAll(() => key = JsonWebKey.generate('RS256', keyBitLength: 2048));

  setUp(() {
    fake = FakePorts();
    browser = FakeBrowser();
    server = FakeServer(key)..browser = browser;
  });

  final library = find.text('Library for Alex');
  final step = find.byKey(const ValueKey('photos-backup-step'));
  final skip = find.byKey(const ValueKey('photos-backup-onboarding-skip'));
  final formSkip = find.byKey(const ValueKey('photos-backup-setup-skip'));
  final submit = find.byKey(const ValueKey('photos-backup-setup-submit'));
  final settings = find.byKey(
    const ValueKey('photos-backup-onboarding-settings'),
  );

  /// A phone on which the person follows [home] and has not signed in to it.
  Future<void> arrange(
    WidgetTester tester, {
    TargetPlatform on = TargetPlatform.android,
  }) async {
    if (on == TargetPlatform.iOS) {
      ExclusionRunner()
        ..install()
        ..answer = true;
    } else {
      platform(on);
    }
    phone = (await tester.runAsync(Phone.create))!;
    addTearDown(phone.dispose);
    await real(tester, () => phone.seed(signIn: false));
    phone.accountsSelectionFile.writeAsStringSync(
      jsonEncode({'account': null, 'pendingServer': home}),
    );
  }

  /// Starts the app, again when it was running: as after a restart of the phone.
  Future<void> launch(
    WidgetTester tester, {
    bool ports = true,
    bool production = false,
  }) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpWidget(
      StubeApp(
        httpClient: server.client,
        openStorage: phone.open,
        secrets: phone.secrets,
        browser: browser,
        lockTimeout: const Duration(milliseconds: 500),
        libraryContentBuilder: (s) => ListView(
          key: const ValueKey<String>('photos-library-scroll'),
          children: [Text('Library for ${s.record.name}')],
        ),
        backupOnboarding: ports ? fake.ports : null,
        offerBackupAfterSignIn: production,
      ),
    );
    await settleOrFail(
      tester,
      done: () => [
        library,
        step,
        find.byType(FilledButton),
      ].any((shown) => shown.evaluate().isNotEmpty),
      what: 'the Library or the sign-in step',
    );
  }

  Future<void> signIn(WidgetTester tester) async {
    await tester.tap(find.byType(FilledButton));
    await settleOrFail(
      tester,
      done: () => library.evaluate().isNotEmpty || step.evaluate().isNotEmpty,
      what: 'the step or the Library',
    );
  }

  Future<void> start(WidgetTester tester) async {
    await launch(tester);
    await signIn(tester);
  }

  Future<void> answerRead(WidgetTester tester, LibraryAccess media) async {
    fake.reads.last.complete(access(media));
    await tester.pump();
  }

  Future<void> skipToLibrary(WidgetTester tester) async {
    await tester.tap(skip);
    await settle(tester, done: () => library.evaluate().isNotEmpty);
    expect(library, findsOneWidget);
  }

  /// The stored sign-in is gone: the next start asks to sign in again.
  void endSession() => phone.secrets.values.remove(phone.secretKeyOf(subject));

  testWidgets('onboarding_completes_to_timeline', (tester) async {
    await arrange(tester);
    await start(tester);
    expect(find.text('Library for Alex'), findsNothing);
    await answerRead(tester, LibraryAccess.full);
    fake.countReplies.single.complete(312);
    await tester.pump();
    expect(find.textContaining('312 photos and videos'), findsOneWidget);

    await tester.tap(submit);
    await tester.pump();
    fake.registerReplies.single.complete();
    await tester.pump();
    fake.startReplies.single.complete();
    await settle(
      tester,
      done: () => find.text('Library for Alex').evaluate().isNotEmpty,
    );

    expect(find.text('Library for Alex'), findsOneWidget);
    expect(
      fake.registrations.single.scope,
      backupScopeFor(Uri.parse(home), subject),
    );
    expect(fake.calls, ['read', 'count', 'register', 'start']);
  });

  testWidgets('denied_permission_shows_settings_link', (tester) async {
    await arrange(tester);
    await start(tester);

    await answerRead(tester, LibraryAccess.denied);
    // Android: asked first, and the settings once that comes back denied.
    await tester.tap(
      find.byKey(const ValueKey('photos-backup-onboarding-allow')),
    );
    await tester.pump();
    fake.requests.single.complete(access(LibraryAccess.denied));
    await tester.pump();

    expect(settings, findsOneWidget);
    await tester.tap(settings);
    expect(fake.settingsOpened, 1);
    expect(find.text('Library for Alex'), findsNothing);
    expect(fake.calls, [
      'read',
      'request',
      'settings',
    ], reason: 'no count, register or scan');

    await tester.tap(skip);
    await settle(
      tester,
      done: () => find.text('Library for Alex').evaluate().isNotEmpty,
    );
    expect(find.text('Library for Alex'), findsOneWidget);
  });

  testWidgets('skip_backup_still_shows_timeline', (tester) async {
    await arrange(tester);
    await start(tester);
    await answerRead(tester, LibraryAccess.notDetermined);

    await tester.tap(skip);
    await settle(
      tester,
      done: () => find.text('Library for Alex').evaluate().isNotEmpty,
    );

    expect(find.text('Library for Alex'), findsOneWidget);
    expect(fake.calls, [
      'read',
    ], reason: 'no request, count, registration or run');
  });

  testWidgets(
    'a skip from the form shows the timeline with nothing registered',
    (tester) async {
      await arrange(tester);
      await start(tester);
      await answerRead(tester, LibraryAccess.full);

      await tester.tap(formSkip);
      await settle(
        tester,
        done: () => find.text('Library for Alex').evaluate().isNotEmpty,
      );

      expect(find.text('Library for Alex'), findsOneWidget);
      expect(fake.registrations, isEmpty);
      expect(fake.starts, isEmpty);
    },
  );

  testWidgets('a_step_the_app_was_killed_on_is_shown_again', (tester) async {
    await arrange(tester);
    await start(tester);
    await answerRead(tester, LibraryAccess.notDetermined);
    await tester.tap(
      find.byKey(const ValueKey('photos-backup-onboarding-allow')),
    );
    await tester.pump();

    // The app goes while the system is asking: nothing was answered.
    await launch(tester);
    expect(step, findsOneWidget);
    expect(library, findsNothing);

    await answerRead(tester, LibraryAccess.notDetermined);
    await skipToLibrary(tester);
    await launch(tester);
    expect(library, findsOneWidget);
    expect(step, findsNothing);
  });

  testWidgets('the_system_back_is_no_answer', (tester) async {
    await arrange(tester);
    await start(tester);

    await tester.binding.handlePopRoute();
    await elapse(tester);

    await launch(tester);
    expect(step, findsOneWidget);
  });

  testWidgets('a_backup_set_up_from_the_step_is_an_answer', (tester) async {
    await arrange(tester);
    await start(tester);
    await answerRead(tester, LibraryAccess.full);
    fake.countReplies.single.complete(3);
    await tester.pump();
    await tester.tap(submit);
    await tester.pump();
    fake.registerReplies.single.complete();
    await tester.pump();
    fake.startReplies.single.complete();
    await settle(tester, done: () => library.evaluate().isNotEmpty);

    await launch(tester);
    expect(library, findsOneWidget);
    expect(step, findsNothing);
  });

  testWidgets('the_iphone_is_not_told_about_photo_places', (tester) async {
    final places = find.textContaining('where photos were taken');
    await arrange(tester, on: TargetPlatform.iOS);
    await start(tester);
    await answerRead(tester, LibraryAccess.notDetermined);

    expect(find.textContaining('Stube Photos reads'), findsOneWidget);
    expect(places, findsNothing);
  });

  testWidgets('the_first_sign_in_offers_backup_once', (tester) async {
    await arrange(tester);
    await start(tester);
    await answerRead(tester, LibraryAccess.notDetermined);
    expect(find.text(_title), findsOneWidget);
    expect(find.text('Not now'), findsOneWidget);
    await skipToLibrary(tester);
    expect(fake.calls, ['read'], reason: 'nothing was asked of the system');

    await launch(tester);
    expect(library, findsOneWidget);

    endSession();
    await launch(tester);
    await signIn(tester);
    expect(library, findsOneWidget);
    expect(step, findsNothing);
  });

  testWidgets('a_session_from_before_is_never_offered_it', (tester) async {
    await arrange(tester);
    phone.accountsSelectionFile.deleteSync();
    await real(tester, phone.seed);
    await launch(tester);
    expect(library, findsOneWidget);

    endSession();
    await launch(tester);
    await signIn(tester);

    expect(library, findsOneWidget);
    expect(step, findsNothing);
    expect(fake.calls, isEmpty);
  });

  testWidgets('another_account_on_the_phone_does_not_stop_a_new_one', (
    tester,
  ) async {
    await arrange(tester);
    await real(tester, () async {
      final second = serverAt(_secondServer, name: 'Second server');
      await FileServerStorage(File('${phone.root.path}/servers.json'))
          .save([serverAt(home), second]);
      await phone.sessions().adopt(
        second,
        signedIn(
          account: 'stube:identity:account:bea',
          name: 'Bea',
          refresh: 'refresh-bea',
          sid: 'session-bea',
        ),
      );
    });

    await start(tester);

    expect(step, findsOneWidget);
  });

  for (final (name, devices) in [('one device', 1), ('two devices', 2)]) {
    testWidgets('an_account_with_a_backup_is_not_offered_it: $name', (
      tester,
    ) async {
      await arrange(tester);
      await real(tester, () async {
        final file = File(
          '${AccountDirectories(phone.accounts).durableFor(Uri.parse(home), subject).path}'
          '/$backupLedgerFileName',
        )..parent.createSync(recursive: true);
        final scope = backupScopeFor(Uri.parse(home), subject);
        final ledger = await BackupLedger.open(NativeDatabase(file), scope);
        for (var i = 0; i < devices; i++) {
          await ledger.registerDevice(
            id: 'dev-$i',
            owner: scope,
            household: 'h1',
            name: 'Phone $i',
            createdAt: DateTime.utc(2026),
          );
        }
        await ledger.close();
      });

      await start(tester);

      expect(library, findsOneWidget);
      expect(step, findsNothing);
      expect(fake.calls, isEmpty);
    });
  }

  testWidgets('the_step_is_in_german', (tester) async {
    tester.platformDispatcher.localesTestValue = const [Locale('de', 'DE')];
    addTearDown(tester.platformDispatcher.clearLocalesTestValue);
    await arrange(tester);
    await start(tester);

    await answerRead(tester, LibraryAccess.notDetermined);
    expect(find.text('Sicherung einrichten'), findsOneWidget);
    expect(find.text('Sichere deine Fotos und Videos'), findsOneWidget);
    expect(find.text(_title), findsNothing);
    expect(find.text('Nicht jetzt'), findsOneWidget);
  });

  testWidgets('production_offers_it with the ports of the Backup screen', (
    tester,
  ) async {
    await arrange(tester);
    await launch(tester, ports: false, production: true);
    await signIn(tester);

    expect(step, findsOneWidget);
    await settle(tester, done: () => skip.evaluate().isNotEmpty);
    await skipToLibrary(tester);
  });

  testWidgets('production_offers_it: startPhotos arms it', (tester) async {
    StubeApp? app;
    startPhotos(TargetPlatform.android, (widget) => app = widget as StubeApp);

    expect(app!.offerBackupAfterSignIn, isTrue);
  });

  testWidgets(
    'without ports, outside production, the timeline comes straight',
    (tester) async {
      await arrange(tester);
      await launch(tester, ports: false);
      await signIn(tester);

      expect(library, findsOneWidget);
      expect(step, findsNothing);
    },
  );
}
