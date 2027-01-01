// The Settings page behind the avatar: who is signed in, then Backup, Account, About and
// Sign out. Every entry of the old account menu is on it.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:package_info_plus/package_info_plus.dart';
import 'package:photos/backup_pill.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

void main() {
  late Directory locks;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-settings');
    PackageInfo.setMockInitialValues(
      appName: 'Stube Photos',
      packageName: 'dev.stube.photos',
      version: '0.1.0',
      buildNumber: '33',
      buildSignature: '',
    );
  });
  tearDown(() => locks.delete(recursive: true));

  AccountSession session() {
    final server = serverAt(home, name: 'Family server');
    final record = AccountRecord(
      server: Uri.parse(home),
      accountId: 'stube:identity:account:ada',
      name: 'Ada',
    );
    return AccountSession(
      record: record,
      server: server,
      tokens: TokenManager.forAccount(
        server: record.server,
        accountId: record.accountId,
        secrets: FakeSecrets(),
        tokenEndpoint: server.metadata!.tokenEndpoint,
        clientId: 'stube-app-photos',
        lockDirectory: locks,
      ),
    );
  }

  final page = find.byKey(const ValueKey<String>('photos-settings'));
  Finder row(String title) =>
      find.descendant(of: page, matching: find.widgetWithText(ListTile, title));

  Future<void> open(
    WidgetTester tester,
    AccountSession active, {
    List<SignedInAccountChoice> choices = const [],
    void Function(AccountSession)? onBackup,
    ValueNotifier<bool>? imports,
    ValueNotifier<AccountSession?>? recovery,
    Future<BackupSummary?> Function()? summary,
    bool Function()? running,
    Listenable? changes,
    ValueNotifier<StubeLanguage>? language,
  }) async {
    final says = language ?? ValueNotifier(StubeLanguage.english);
    await tester.pumpWidget(
      MaterialApp(
        builder: (_, navigator) => ValueListenableBuilder(
          valueListenable: says,
          builder: (_, language, _) =>
              StubeLanguageScope(language: language, child: navigator!),
        ),
        theme: StubeTheme.light(),
        home: SignedInScreen(
          session: active,
          httpClient: MockClient((_) async => http.Response('{}', 404)),
          isSessionActive: (_) => true,
          onAuthenticationFailure: (_) async {},
          accountChoices: choices,
          onSignOut: (_) async {},
          onBackup: onBackup,
          backupSummary: (_) async => summary == null
              ? const BackupSummary(BackupPillKind.waiting, count: 12)
              : summary(),
          backupRunning: running == null ? null : (_) => running(),
          backupChanges: changes,
          importsOffered: (_) => imports,
          onImports: imports == null ? null : (_) {},
          recoveryOffered: recovery,
          onRecoverImports: (_) {},
          libraryContentBuilder: (_) => const Text('Library slot'),
        ),
      ),
    );
    await tester.tap(find.byTooltip(RegExp(r'^(Account|Konto)$')));
    await tester.pumpAndSettle();
  }

  testWidgets('it_says_who_is_signed_in_and_where', (tester) async {
    await open(tester, session(), onBackup: (_) {});

    expect(find.widgetWithText(AppBar, 'Settings'), findsOneWidget);
    for (final words in ['Ada', 'Backup', 'About']) {
      expect(find.descendant(of: page, matching: find.text(words)), findsOne);
    }
    expect(row('Photo backup'), findsOne);
    expect(find.text('12 to back up'), findsOne);
    expect(row('Licences'), findsOne);
    // Like the rows around it, it has no leading icon.
    expect(tester.widget<ListTile>(row('Licences')).leading, isNull);
    expect(row('Server'), findsOne);
    expect(find.text('Family server\nhome.example.org'), findsOne);
    expect(row('Sign out'), findsOne);
    expect(find.text('App 0.1.0 (33)\nStube 0.1.0'), findsOne);
    // No other account and nothing shared: neither is offered.
    expect(find.text('Account'), findsNothing);
    expect(row('Shared photos'), findsNothing);
    expect(row('Remove unfinished imports'), findsNothing);
  });

  testWidgets('another_account_is_a_switch_to_row', (tester) async {
    var switched = 0;
    await open(
      tester,
      session(),
      choices: [
        (
          accountKey: 'other',
          label: 'Alex on https://other.example.org',
          name: 'Alex',
          email: null,
          address: 'https://other.example.org',
          explanation: null,
          onSelected: () => switched++,
        ),
      ],
    );

    expect(find.text('Account'), findsOne);
    expect(find.text('other.example.org'), findsOne);
    await tester.tap(row('Switch to Alex'));
    await tester.pumpAndSettle();

    expect(switched, 1);
    expect(page, findsNothing);
  });

  testWidgets('shared_photos_and_the_cleanup_show_only_while_offered', (
    tester,
  ) async {
    final active = session();
    final imports = ValueNotifier(false);
    final recovery = ValueNotifier<AccountSession?>(null);
    await open(tester, active, imports: imports, recovery: recovery);
    expect(row('Shared photos'), findsNothing);

    imports.value = true;
    recovery.value = active;
    await tester.pumpAndSettle();

    expect(row('Shared photos'), findsOne);
    expect(
      tester.getTopLeft(row('Remove unfinished imports')).dy,
      greaterThan(tester.getTopLeft(row('Shared photos')).dy),
    );
  });

  testWidgets('back_from_backup_returns_to_settings', (tester) async {
    late BuildContext context;
    await open(
      tester,
      session(),
      onBackup: (_) => Navigator.of(context).push(
        MaterialPageRoute<void>(builder: (_) => const Text('Backup screen')),
      ),
    );
    context = tester.element(page);

    await tester.tap(row('Photo backup'));
    await tester.pumpAndSettle();
    expect(find.text('Backup screen'), findsOne);
    Navigator.of(context).pop();
    await tester.pumpAndSettle();

    expect(page, findsOne);
  });

  for (final (language, signOut, behind) in [
    (StubeLanguage.german, 'Abmelden', 'Schließen'),
    (StubeLanguage.germanFormal, 'Abmelden', 'Schließen'),
    (StubeLanguage.english, 'Sign out', 'Dismiss'),
  ]) {
    testWidgets('the_sign_out_question_speaks_${language.name}', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      await open(tester, session(), language: ValueNotifier(language));
      await tester.ensureVisible(row(signOut));
      await tester.tap(row(signOut));
      await tester.pumpAndSettle();

      expect(find.bySemanticsLabel(behind), findsOneWidget);
      semantics.dispose();
    });
  }

  testWidgets('cancelling_sign_out_stays_on_settings', (tester) async {
    await open(tester, session());

    await tester.ensureVisible(row('Sign out'));
    await tester.tap(row('Sign out'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(TextButton, 'Cancel'));
    await tester.pumpAndSettle();

    expect(page, findsOne);
  });

  testWidgets('it_fits_a_narrow_phone_at_twice_the_text_size', (tester) async {
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);

    await open(tester, session(), onBackup: (_) {});

    expect(tester.takeException(), isNull);
    await tester.scrollUntilVisible(
      row('Sign out'),
      200,
      scrollable: find.descendant(of: page, matching: find.byType(Scrollable)),
    );
    expect(row('Sign out').hitTestable(), findsOne);
  });

  testWidgets('a_short_page_starts_under_the_bar', (tester) async {
    tester.view.physicalSize = const Size(400, 1600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);

    await open(tester, session(), onBackup: (_) {});

    final bar = tester
        .getBottomLeft(find.widgetWithText(AppBar, 'Settings'))
        .dy;
    expect(tester.getTopLeft(find.text('Ada')).dy - bar, lessThan(48));
  });

  testWidgets('the_backup_line_follows_a_run_while_the_page_is_open', (
    tester,
  ) async {
    var summary = const BackupSummary(BackupPillKind.backingUp, count: 3);
    var running = true;
    final changes = ValueNotifier(0);
    await open(
      tester,
      session(),
      onBackup: (_) {},
      summary: () async => summary,
      running: () => running,
      changes: changes,
    );
    expect(find.text('Backing up 3'), findsOne);

    summary = const BackupSummary(BackupPillKind.backingUp, count: 1);
    await tester.pump(const Duration(seconds: 5));
    await tester.pump();
    expect(find.text('Backing up 1'), findsOne);

    running = false;
    summary = const BackupSummary(BackupPillKind.waiting, count: 7);
    changes.value++;
    await tester.pump();
    await tester.pump();
    expect(find.text('7 to back up'), findsOne);
  });

  testWidgets('a_backup_that_cannot_be_told_says_what_the_row_opens', (
    tester,
  ) async {
    await open(
      tester,
      session(),
      onBackup: (_) {},
      summary: () async => const BackupSummary(BackupPillKind.unknown),
    );

    expect(find.text('What is backed up, and when'), findsOne);
  });

  testWidgets('a_language_arriving_while_the_page_is_open_changes_its_words', (
    tester,
  ) async {
    final language = ValueNotifier(StubeLanguage.english);
    await open(
      tester,
      session(),
      onBackup: (_) {},
      language: language,
      choices: [
        (
          accountKey: 'other',
          label: 'Alex on https://other.example.org',
          name: 'Alex',
          email: null,
          address: 'https://other.example.org',
          explanation: null,
          onSelected: () {},
        ),
      ],
    );

    language.value = StubeLanguage.german;
    await tester.pumpAndSettle();

    for (final words in [
      'Einstellungen',
      'Sicherung',
      'Fotosicherung',
      '12 noch zu sichern',
      'Konto',
      'Zu Alex wechseln',
      'Info',
      'Lizenzen',
      'Open-Source-Software und Schriften',
      'Abmelden',
    ]) {
      expect(
        find.descendant(of: page, matching: find.text(words)),
        findsOne,
        reason: words,
      );
    }
    for (final english in ['Settings', 'About', 'Licences', 'Sign out']) {
      expect(find.text(english), findsNothing, reason: english);
    }
  });

  testWidgets('it_fits_a_narrow_phone_at_twice_the_text_size_in_german', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);

    await open(
      tester,
      session(),
      onBackup: (_) {},
      language: ValueNotifier(StubeLanguage.germanFormal),
    );

    expect(tester.takeException(), isNull);
  });

  testWidgets('one_item_being_sent_is_said_in_the_singular_in_german', (
    tester,
  ) async {
    await open(
      tester,
      session(),
      onBackup: (_) {},
      summary: () async =>
          const BackupSummary(BackupPillKind.backingUp, count: 1),
      language: ValueNotifier(StubeLanguage.german),
    );

    expect(find.text('1 wird gesichert'), findsOne);
  });
}
