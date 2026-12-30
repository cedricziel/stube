// The backup onboarding in the signed-in app (mobile-apps 17.1): shown before the Library only
// when its ports are given, once per account, with every call scoped to the current session.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/backup_enrollment.dart' show backupScopeFor;
import 'package:photos/backup/library_source.dart' show LibraryAccess;
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';

import 'support/app_fixture.dart';
import 'support/onboarding_ports.dart';

const _secondServer = 'https://second.example.org';

class _Sessions extends AccountSessions {
  _Sessions(Directory base, SecretStore secrets, this.sessions)
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
      );

  final List<AccountSession> sessions;
  var signOutCalls = 0;

  @override
  Future<SignOutOutcome> signOut(AccountSession session) async {
    signOutCalls++;
    sessions.removeWhere(
      (c) => c.record.accountKey == session.record.accountKey,
    );
    return const AccountSignedOut(revoked: true);
  }

  @override
  Future<RestoreResult> restore(List<Server> servers) async =>
      RestoreResult(sessions: sessions);

  @override
  Future<RestoreResult> restoreAccount(
    String accountKey,
    List<Server> servers,
  ) async => RestoreResult(
    sessions: [
      for (final s in sessions)
        if (s.record.accountKey == accountKey) s,
    ],
  );
}

final _shownSecondServer = _secondServer.replaceFirst('https://', '');

void main() {
  late Phone phone;
  late AccountSession alex;
  late AccountSession bea;
  late FakePorts fake;

  setUp(() => fake = FakePorts());

  Future<void> arrange(WidgetTester tester) async {
    platform(TargetPlatform.android);
    phone = (await tester.runAsync(Phone.create))!;
    addTearDown(phone.dispose);
    final accounts = (await tester.runAsync(() async {
      final second = serverAt(_secondServer, name: 'Second server');
      final servers = [serverAt(home, name: 'Home server'), second];
      final manager = phone.sessions();
      await phone.accounts.create(recursive: true);
      await FileServerStorage(File('${phone.root.path}/servers.json'))
          .save(servers);
      final a =
          (await manager.adopt(servers.first, signedIn())) as SessionAdopted;
      final b = (await manager.adopt(
        second,
        signedIn(
          account: 'stube:identity:account:bea',
          name: 'Bea',
          refresh: 'refresh-bea',
          sid: 'session-bea',
        ),
      )) as SessionAdopted;
      phone.accountsSelectionFile.writeAsStringSync(
        jsonEncode({
          'account': a.session.record.accountKey,
          'pendingServer': null,
        }),
      );
      return [a.session, b.session];
    }))!;
    alex = accounts[0];
    bea = accounts[1];
  }

  Future<void> start(WidgetTester tester, {bool onboarding = true}) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      StubeApp(
        httpClient: silentNetwork(),
        openStorage: phone.open,
        secrets: phone.secrets,
        createSessions: (base) => _Sessions(base, phone.secrets, [alex, bea]),
        libraryContentBuilder: (s) => ListView(
          key: const ValueKey<String>('photos-library-scroll'),
          children: [Text('Library for ${s.record.name}')],
        ),
        backupOnboarding: onboarding ? fake.ports : null,
      ),
    );
    await settle(
      tester,
      done: () =>
          find.text('Library for Alex').evaluate().isNotEmpty ||
          find.text('Back up your photos and videos').evaluate().isNotEmpty,
    );
  }

  final skip = find.byKey(const ValueKey('photos-backup-onboarding-skip'));
  final formSkip = find.byKey(const ValueKey('photos-backup-setup-skip'));
  final submit = find.byKey(const ValueKey('photos-backup-setup-submit'));
  final settings = find.byKey(
    const ValueKey('photos-backup-onboarding-settings'),
  );

  Future<void> answerRead(WidgetTester tester, LibraryAccess media) async {
    fake.reads.last.complete(access(media));
    await tester.pump();
  }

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
      backupScopeFor(alex.record.server, alex.record.accountId),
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

  testWidgets('without ports, as in production, the timeline comes straight', (
    tester,
  ) async {
    await arrange(tester);
    await start(tester, onboarding: false);

    expect(find.text('Library for Alex'), findsOneWidget);
    expect(find.text('Back up your photos and videos'), findsNothing);
    expect(fake.calls, isEmpty);
  });

  testWidgets('finishing is per account: the next one is offered it again', (
    tester,
  ) async {
    await arrange(tester);
    await start(tester);
    await answerRead(tester, LibraryAccess.notDetermined);
    await tester.tap(skip);
    await settle(
      tester,
      done: () => find.text('Library for Alex').evaluate().isNotEmpty,
    );
    fake.calls.clear();
    final reads = fake.reads.length;

    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(ValueKey<String>('photos-account:Bea on $_shownSecondServer')),
    );
    await settle(
      tester,
      done: () =>
          find.text('Back up your photos and videos').evaluate().isNotEmpty,
    );

    expect(find.text('Library for Bea'), findsNothing);
    expect(fake.reads, hasLength(reads + 1));
    expect(
      (fake.readScopes.last as AccountScope).account,
      bea.record.accountId,
    );
  });
}
