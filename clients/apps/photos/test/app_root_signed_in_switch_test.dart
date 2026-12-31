import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/app_root.dart';
import 'package:photos/main.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';

import 'support/album_session.dart';
import 'support/app_fixture.dart';
import 'support/identity_fixture.dart';

const _second = 'https://second.example.org';
const _third = 'https://third.example.org';

class _Restored extends AccountSessions {
  _Restored(
    Directory base,
    SecretStore secrets,
    this.result, {
    this.gate,
    this.freshStarted,
    super.httpClient,
  }) : super(
         base: base,
         secrets: secrets,
         hooks: const AccountSignOutHooks.none(),
         restoreLockTimeout: const Duration(milliseconds: 60),
         storageLockTimeout: const Duration(milliseconds: 60),
       );
  RestoreResult result;
  final Completer<void>? gate;
  final Completer<void>? freshStarted;
  Completer<void> targetStarted = Completer<void>();
  Completer<RestoreResult> targetResult = Completer<RestoreResult>();
  RestoreResult? targetFreshResult;
  SignOutOutcome? signOutOutcome;
  Completer<void>? signOutStarted;
  Completer<void>? allowSignOut;
  var signOutCalls = 0;
  late String targetAccountKey;
  late List<Server> targetServers;
  var restores = 0;
  @override
  Future<RestoreResult> restore(List<Server> servers) async {
    final first = restores++ == 0;
    if (first) return result;
    if (!first && freshStarted?.isCompleted == false) freshStarted!.complete();
    await gate?.future;
    return result;
  }

  @override
  Future<RestoreResult> restoreAccount(
    String accountKey,
    List<Server> servers,
  ) {
    if (targetStarted.isCompleted) {
      targetStarted = Completer<void>();
      targetResult = Completer<RestoreResult>();
    }
    targetAccountKey = accountKey;
    targetServers = servers;
    if (!targetStarted.isCompleted) targetStarted.complete();
    return targetResult.future;
  }

  Future<RestoreResult> restoreTargetFresh() async =>
      targetFreshResult ??
      await super.restoreAccount(targetAccountKey, targetServers);

  @override
  Future<SignOutOutcome> signOut(AccountSession session) async {
    signOutCalls++;
    if (signOutStarted?.isCompleted == false) signOutStarted!.complete();
    await allowSignOut?.future;
    final outcome = signOutOutcome;
    if (outcome != null) return outcome;
    final result = await super.signOut(session);
    if (result is AccountSignedOut) {
      this.result = RestoreResult(
        sessions: [
          for (final item in this.result.sessions)
            if (item.record.accountKey != session.record.accountKey) item,
        ],
        unavailable: this.result.unavailable,
        signedOut: this.result.signedOut,
      );
    }
    return result;
  }
}

void main() {
  late Phone phone;
  late AccountSession base;
  late AccountSession beaSession;
  late _Restored restored;
  var writes = 0;
  late JsonWebKey signInKey;
  setUpAll(() => signInKey = JsonWebKey.generate('RS256', keyBitLength: 2048));
  setUp(() async => phone = await Phone.create());
  tearDown(() => phone.dispose());
  File selectionFile() => File('${phone.accounts.path}/selection.json');
  Map<String, Object?> stored() =>
      jsonDecode(selectionFile().readAsStringSync()) as Map<String, Object?>;
  Map<String, Object?> storedSignOutRecovery() =>
      stored()['signOutRecovery'] as Map<String, Object?>;
  AccountSession account(
    String id, {
    String origin = home,
    String? name,
    String? email,
    String? household,
    String? rawServer,
  }) {
    final server = serverAt(origin, name: 'Family server');
    return AccountSession(
      record: AccountRecord(
        server: Uri.parse(rawServer ?? origin),
        accountId: 'stube:identity:account:$id',
        name: name,
        email: email,
        household: household,
      ),
      server: server,
      tokens: base.tokens,
    );
  }

  AccountSession withRecord(
    AccountSession session, {
    String? name,
    String? email,
  }) {
    final old = session.record;
    return AccountSession(
      record: AccountRecord(
        server: old.server,
        accountId: old.accountId,
        household: old.household,
        name: name ?? old.name,
        email: email ?? old.email,
        sessionId: old.sessionId,
      ),
      server: session.server,
      tokens: session.tokens,
    );
  }

  /// Waits until no account lock is held. An app closed earlier in the test runs on the test
  /// clock: its refresh finishes and lets go only while the test pumps, never during the real wait
  /// of the next restore.
  Future<void> accountLocksFree(WidgetTester tester) async {
    final locks = Directory('${phone.accounts.path}/locks');
    bool held() =>
        locks.existsSync() &&
        locks.listSync().any((entry) => entry.path.endsWith('.lock'));
    // What the closed app has queued behind the screen, the count of new albums, asks first.
    await elapse(tester);
    do {
      await settleOrFail(
        tester,
        done: () => !held(),
        what: 'the account locks to be free',
        timeout: const Duration(seconds: 60),
      );
    } while (held());
  }

  Future<void> start(
    WidgetTester tester,
    List<AccountSession> accounts, {
    List<UnavailableAccount> unavailable = const [],
    bool unreadable = false,
    bool failWrite = false,
    Set<int> failWriteCalls = const {},
    bool realRestore = false,
    String? selectedAccount,
    String? pendingServer,
    bool preserveSelection = false,
    List<String>? selectionLogs,
    Future<String> Function(File file)? selectionRead,
    Completer<void>? gate,
    Completer<void>? freshStarted,
    SignOutOutcome? signOutOutcome,
    Completer<void>? signOutStarted,
    Completer<void>? allowSignOut,
    Completer<void>? markerWritten,
    Completer<void>? allowMarkerWrite,
    Future<void> Function(File file, String contents)? selectionAfterWrite,
    List<Server>? restoreServers,
    http.Client? httpClient,
    BrowserAuthenticator? browser,
    DateTime Function()? now,
  }) async {
    // No test here expects a locked restore.
    if (realRestore) await accountLocksFree(tester);
    final actualRestore = realRestore
        ? await real(
            tester,
            () => phone.sessions().restore(
              restoreServers ?? [serverAt(home), serverAt(_second)],
            ),
          )
        : null;
    phone.accounts.createSync(recursive: true);
    if (unreadable) {
      if (selectionFile().existsSync()) selectionFile().deleteSync();
      Directory(selectionFile().path).createSync();
    } else if (!preserveSelection) {
      selectionFile().writeAsStringSync(
        jsonEncode({
          'account': selectedAccount ?? accounts.first.record.accountKey,
          'pendingServer': pendingServer,
        }),
      );
    }
    writes = 0;
    await tester.pumpWidget(
      StubeApp(
        httpClient: NoNewCounts(httpClient ?? silentNetwork()),
        browser: browser,
        openStorage: phone.open,
        secrets: phone.secrets,
        now: now,
        lockTimeout: const Duration(milliseconds: 200),
        selectionLog: selectionLogs?.add,
        selectionWrite: (file, contents) async {
          writes++;
          if (failWrite || failWriteCalls.contains(writes)) {
            throw const SelectionWriteException();
          }
          file.writeAsStringSync(contents);
        },
        selectionAfterWrite: (file, contents) async {
          if ((jsonDecode(contents) as Map).containsKey('signOutRecovery') &&
              markerWritten?.isCompleted == false) {
            markerWritten!.complete();
            await allowMarkerWrite?.future;
          }
          await selectionAfterWrite?.call(file, contents);
        },
        selectionRead: selectionRead ?? (file) async => file.readAsStringSync(),
        createSessions: (folder) {
          restored = _Restored(
            folder,
            phone.secrets,
            actualRestore ??
                RestoreResult(sessions: accounts, unavailable: unavailable),
            gate: gate,
            freshStarted: freshStarted,
            httpClient: httpClient,
          );
          restored
            ..signOutOutcome = signOutOutcome
            ..signOutStarted = signOutStarted
            ..allowSignOut = allowSignOut;
          return restored;
        },
      ),
    );
    await settle(tester);
    await elapse(tester);
  }

  Future<List<AccountSession>> pair(WidgetTester tester) async {
    base = (await real(
      tester,
      () => phone.seed(servers: [serverAt(home), serverAt(_second)]),
    ))!;
    final second = await real(
      tester,
      () => phone.sessions().adopt(
        serverAt(_second),
        signedIn(account: 'stube:identity:account:bea', name: 'Bea'),
      ),
    );
    beaSession = (second as SessionAdopted).session;
    return [base, beaSession];
  }

  Future<void> accountMenu(WidgetTester tester) async {
    if (find
        .byKey(const ValueKey<String>('photos-settings'))
        .evaluate()
        .isNotEmpty) {
      return;
    }
    await tester.tap(find.byTooltip(RegExp(r'^(Account|Konto)$')));
    await tester.pumpAndSettle();
  }

  /// Leaves Settings, so that the Library under it can be looked at.
  Future<void> closeSettings(WidgetTester tester) async {
    if (find
        .byKey(const ValueKey<String>('photos-settings'))
        .evaluate()
        .isEmpty) {
      return;
    }
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
  }

  Future<void> picker(WidgetTester tester) async {
    await accountMenu(tester);
  }

  Future<void> albums(WidgetTester tester) async {
    final tab = find.bySemanticsLabel(RegExp(r'^Albums\nTab '));
    await tester.tap(tab);
    // The list loads on opening, and a test may hold its answer back.
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
  }

  Future<void> confirmSignOut(WidgetTester tester) async {
    await accountMenu(tester);
    await tester.ensureVisible(find.widgetWithText(ListTile, 'Sign out'));
    await tester.pump();
    await tester.tap(find.widgetWithText(ListTile, 'Sign out'));
    await tester.pumpAndSettle();
    expect(find.textContaining('aren’t sent twice'), findsOneWidget);
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await tester.pumpAndSettle();
  }

  /// Waits, in real time, for [done] and fails naming what is missing: [settle] gives up quietly
  /// after a few seconds, which a busy machine's real restore I/O can outlast.
  Future<void> settleUntil(WidgetTester tester, bool Function()? done) =>
      done == null
      ? settle(tester)
      : settleOrFail(
          tester,
          done: done,
          what: 'the screen the restore leads to',
          timeout: const Duration(seconds: 60),
        );

  Future<void> finishRestore(
    WidgetTester tester, {
    bool Function()? done,
  }) async {
    await tester.pump();
    await elapse(tester);
    await restored.targetStarted.future;
    final fresh = await real(tester, restored.restoreTargetFresh);
    restored.targetResult.complete(fresh);
    await elapse(tester);
    await settleUntil(tester, done);
  }

  Future<void> revalidationStarted(
    WidgetTester tester,
    Completer<void> started,
  ) async {
    await tester.pump();
    await elapse(tester);
    expect(started.isCompleted, isTrue);
  }

  String label(String who, [String origin = home]) =>
      '$who on ${origin.replaceFirst('https://', '')}';

  Finder accountRow(String label) =>
      find.byKey(ValueKey<String>('photos-account:$label'));
  Future<void> checkConfirmedRevocationCleanupFailure(
    WidgetTester tester, {
    required bool failFollowupRead,
    bool blocked = false,
  }) async {
    final [seededAlex, bea] = await pair(tester);
    final tokenClient = MockClient(
      (_) async => http.Response('{"error":"invalid_grant"}', 400),
    );
    final tokens = TokenManager.forAccount(
      server: seededAlex.server.origin,
      accountId: seededAlex.record.accountId,
      secrets: phone.secrets,
      httpClient: tokenClient,
      tokenEndpoint: seededAlex.server.metadata!.tokenEndpoint,
      clientId: 'stube-app-photos',
      lockDirectory: Directory('${phone.accounts.path}/locks'),
    );
    await real(
      tester,
      () => tokens.adopt(
        TokenSet(
          accessToken: 'expired-access',
          refreshToken: 'revoked-refresh',
          expiresAt: DateTime.now().subtract(const Duration(minutes: 1)),
          scopes: const ['photos:read'],
        ),
        SignedInAccount(
          subject: seededAlex.record.accountId,
          sessionId: 'session-revoked-alex',
          household: 'stube:identity:household:home',
        ),
        server: seededAlex.server.origin,
      ),
    );
    final alex = AccountSession(
      record: seededAlex.record,
      server: seededAlex.server,
      tokens: tokens,
    );
    // The failed invalid_grant cleanup is followed by either an SDK read error
    // or a second delete error in AccountSessions.signOut.
    phone.secrets.failDeletes = true;
    if (failFollowupRead) phone.secrets.failReadOnCall = 2;
    final appClient = MockClient((_) async => http.Response('{}', 500));
    await start(tester, [alex, bea], httpClient: appClient);
    if (blocked) {
      restored.signOutOutcome = const AccountSignOutBlocked(
        SignOutBlock.accountLocked,
      );
    }
    await albums(tester);
    // Only what the person asks for ends the session; the list that loads by itself does not.
    await tester.tap(find.text('Shared with me'));
    await tester.pump();
    await settle(
      tester,
      done: () => find.text('Sign in').evaluate().isNotEmpty,
    );

    expect(find.bySemanticsLabel('Account, Alex'), findsNothing);
    expect(storedSignOutRecovery()['status'], 'revokedSecret');
    expect(stored()['suppressedAccounts'], contains(alex.record.accountKey));
    expect(
      phone.secrets.values,
      contains(refreshTokenKey(alex.record.accountKey)),
      reason: 'the UI must suppress the confirmed revoked secret even when local cleanup fails',
    );

    await tester.pumpWidget(const SizedBox());
    await start(tester, [alex, bea], preserveSelection: true);
    expect(find.bySemanticsLabel('Account, Alex'), findsNothing);
    expect(find.textContaining('Stube ended this session'), findsOneWidget);
    expect(find.textContaining('Open Alex'), findsNothing);
    expect(find.textContaining('Open Bea'), findsOneWidget);
    tokenClient.close();
    appClient.close();
  }

  String semanticsText(WidgetTester tester) => tester
      .binding
      .renderViews
      .first
      .owner!
      .semanticsOwner!
      .rootSemanticsNode!
      .toStringDeep();
  testWidgets('explicit_choice_and_cancel_preserve_selection', (tester) async {
    final [alex, bea] = await pair(tester);
    await start(tester, [alex, bea]);
    final before = selectionFile().readAsStringSync();
    await picker(tester);
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
    expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    expect(selectionFile().readAsStringSync(), before);

    await picker(tester);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    await closeSettings(tester);
    expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    expect(selectionFile().readAsStringSync(), before);

    await picker(tester);
    await tester.tap(accountRow(label('Bea', _second)));
    await finishRestore(
      tester,
      done: () => find.bySemanticsLabel('Account, Bea').evaluate().isNotEmpty,
    );
    await elapse(tester);
    expect(find.bySemanticsLabel('Account, Bea'), findsOneWidget);
    expect(stored()['account'], bea.record.accountKey);
    await tester.pumpWidget(const SizedBox());
    await start(
      tester,
      [alex, bea],
      realRestore: true,
      selectedAccount: bea.record.accountKey,
    );
    await settleUntil(
      tester,
      () => find.bySemanticsLabel('Account, Bea').evaluate().isNotEmpty,
    );
    expect(find.bySemanticsLabel('Account, Bea'), findsOneWidget);
  });

  testWidgets('unavailable_and_unreadable_choices_keep_current_account', (
    tester,
  ) async {
    final [alex, bea] = await pair(tester);
    final dana = account('dana', origin: _second, name: 'Dana').record;
    await start(
      tester,
      [alex],
      unavailable: [
        UnavailableAccount(dana, UnavailableReason.keystoreUnavailable),
      ],
    );
    final before = selectionFile().readAsStringSync();
    await picker(tester);
    final unavailable = label('Dana', _second);
    await tester.tap(accountRow(unavailable));
    expect(
      find.textContaining("This account isn't available right now."),
      findsOneWidget,
    );
    await closeSettings(tester);
    expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    expect(selectionFile().readAsStringSync(), before);
    await tester.pumpWidget(const SizedBox());
    var reads = 0;
    await start(
      tester,
      [alex, bea],
      selectionRead: (file) async {
        if (++reads == 2) throw const FileSystemException();
        return file.readAsString();
      },
    );
    await picker(tester);
    await tester.tap(accountRow(label('Bea', _second)));
    await tester.pumpAndSettle();
    await elapse(tester);
    expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    expect(
      find.text(
        "Couldn't read the saved account choice. This account wasn't switched.",
      ),
      findsOneWidget,
    );
    expect(writes, 0);
  });

  testWidgets('the account menu is in German and switches from there', (
    tester,
  ) async {
    final device = tester.platformDispatcher;
    addTearDown(device.clearLocalesTestValue);
    device.localesTestValue = const [Locale('en')];
    final [alex, bea] = await pair(tester);
    final dana = account('dana', origin: _third, name: 'Dana').record;
    final unnamed = account('nameless', origin: _third).record;
    await start(
      tester,
      [alex, bea],
      unavailable: [
        for (final record in [dana, unnamed])
          UnavailableAccount(record, UnavailableReason.keystoreUnavailable),
      ],
    );
    // The language arrives after the page, as the server's answer does.
    device.localesTestValue = const [Locale('de')];
    await tester.pumpAndSettle();
    await picker(tester);

    final settings = find.byKey(const ValueKey<String>('photos-settings'));
    final said = [
      for (final text in tester.widgetList<Text>(
        find.descendant(of: settings, matching: find.byType(Text)),
      ))
        text.data,
    ];
    // Name and address stand apart: no "name auf server" sentence is split up.
    expect(
      said,
      containsAllInOrder([
        'Sicherung',
        'Fotosicherung',
        'Konto',
        'Zu Bea wechseln',
        'second.example.org',
        'Zu Dana wechseln',
        'third.example.org\nDieses Konto ist gerade nicht verfügbar.',
        'Zu Konto wechseln',
        'third.example.org\nDieses Konto ist gerade nicht verfügbar.',
      ]),
    );
    expect(said, contains('Einstellungen'));
    expect(find.byTooltip('Zurück'), findsOneWidget);

    await tester.tap(find.text('Zu Bea wechseln'));
    await finishRestore(
      tester,
      done: () => find.bySemanticsLabel('Konto, Bea').evaluate().isNotEmpty,
    );
    expect(find.bySemanticsLabel('Konto, Bea'), findsOneWidget);
    expect(stored()['account'], bea.record.accountKey);
  });

  testWidgets('selection_write_failure_keeps_target_and_notice', (
    tester,
  ) async {
    final [alex, bea] = await pair(tester);
    await start(tester, [alex, bea], failWrite: true);
    await picker(tester);
    await tester.tap(accountRow(label('Bea', _second)));
    await finishRestore(
      tester,
      done: () => find.bySemanticsLabel('Account, Bea').evaluate().isNotEmpty,
    );
    expect(
      find.textContaining("This phone couldn't save which account to open"),
      findsOneWidget,
    );
    expect(stored()['account'], alex.record.accountKey);

    // The language of the account can arrive after the notice.
    final device = tester.platformDispatcher;
    addTearDown(device.clearLocalesTestValue);
    device.localesTestValue = const [Locale('de')];
    await tester.pump();
    await tester.pump();
    expect(find.textContaining('Dieses Gerät konnte nicht'), findsOneWidget);
    expect(find.bySemanticsLabel('Konto, Bea'), findsOneWidget);
  });

  testWidgets('revalidation_rejects_a_target_whose_token_was_removed', (
    tester,
  ) async {
    final [alex, bea] = await pair(tester);
    final gate = Completer<void>();
    final started = Completer<void>();
    await start(tester, [alex, bea], gate: gate, freshStarted: started);
    final before = selectionFile().readAsStringSync();
    await picker(tester);
    await tester.tap(accountRow(label('Bea', _second)));
    await revalidationStarted(tester, started);
    phone.secrets.values.remove(refreshTokenKey(bea.record.accountKey));
    gate.complete();
    await finishRestore(
      tester,
      done: () => find
          .textContaining("isn't available to switch")
          .evaluate()
          .isNotEmpty,
    );
    expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    expect(selectionFile().readAsStringSync(), before);
    expect(writes, 0);
    final current = tester.widget<SignedInScreen>(
      find.byType(SignedInScreen, skipOffstage: false),
    );
    expect(
      current.accountChoices.any(
        (choice) => choice.accountKey == bea.record.accountKey,
      ),
      isFalse,
    );
    expect(
      tester
          .widget<SignedInScreen>(
            find.byType(SignedInScreen, skipOffstage: false),
          )
          .accountChoices,
      isEmpty,
    );
  });

  testWidgets('revalidation_rejects_a_target_locked_after_restore', (
    tester,
  ) async {
    final [alex, bea] = await pair(tester);
    final gate = Completer<void>();
    final started = Completer<void>();
    await start(tester, [alex, bea], gate: gate, freshStarted: started);
    final before = selectionFile().readAsStringSync();
    final key = base64Url
        .encode(utf8.encode(bea.record.accountKey))
        .replaceAll('=', '');
    LockFile? lock;
    try {
      await picker(tester);
      await tester.tap(accountRow(label('Bea', _second)));
      await revalidationStarted(tester, started);
      lock = await real(
        tester,
        () => LockFile.acquire(
          File('${phone.accounts.path}/locks/$key.lock'),
          timeout: const Duration(milliseconds: 60),
        ),
      );
      gate.complete();
      await finishRestore(
        tester,
        done: () => find
            .textContaining("isn't available to switch")
            .evaluate()
            .isNotEmpty,
      );
    } finally {
      if (lock != null) await real(tester, lock.release);
    }
    expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    expect(selectionFile().readAsStringSync(), before);
    expect(writes, 0);
    await picker(tester);
    final beaChoice = find.descendant(
      of: accountRow(label('Bea', _second)),
      matching: find.byType(ListTile),
    );
    expect(tester.widget<ListTile>(beaChoice).enabled, isFalse);
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
  });

  testWidgets(
    'target_revalidation_rechecks_durable_revoked_account_suppression',
    (tester) async {
      final [alex, bea] = await pair(tester);
      final gate = Completer<void>();
      final started = Completer<void>();
      await start(tester, [alex, bea], gate: gate, freshStarted: started);
      await picker(tester);
      await tester.tap(accountRow(label('Bea', _second)));
      await revalidationStarted(tester, started);

      final changed = stored()
        ..['suppressedAccounts'] = [bea.record.accountKey];
      selectionFile().writeAsStringSync(jsonEncode(changed));
      gate.complete();
      await finishRestore(
        tester,
        done: () => find
            .text('This account needs a new sign-in before it can be opened.')
            .evaluate()
            .isNotEmpty,
      );

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(accountRow(label('Bea', _second)), findsNothing);
      expect(
        tester
            .widget<SignedInScreen>(
              find.byType(SignedInScreen, skipOffstage: false),
            )
            .accountChoices,
        isEmpty,
      );
    },
  );

  testWidgets('repeated_selection_during_revalidation_opens_once', (
    tester,
  ) async {
    final [alex, bea] = await pair(tester);
    final gate = Completer<void>();
    final started = Completer<void>();
    await start(tester, [alex, bea], gate: gate, freshStarted: started);
    await tester.pumpAndSettle();
    final screen = tester.widget<SignedInScreen>(
      find.byType(SignedInScreen, skipOffstage: false),
    );
    expect(screen.busy, isFalse);
    final select = screen.accountChoices
        .singleWhere((choice) => choice.accountKey == bea.record.accountKey)
        .onSelected!;
    select();
    select();
    await revalidationStarted(tester, started);
    expect(restored.restores, 2);
    expect(writes, 0);
    gate.complete();
    await finishRestore(
      tester,
      done: () => find.bySemanticsLabel('Account, Bea').evaluate().isNotEmpty,
    );
    expect(restored.restores, 2);
    expect(writes, 1);
  });

  testWidgets('format_controls_cannot_distinguish_accounts_without_email', (
    tester,
  ) async {
    await pair(tester);
    final alex = account('current', name: 'Alex');
    final formatted = account(
      'formatted',
      name: 'Al\u200E\u2066\u200B\uFEFFex',
    );
    final visible = account('visible', name: 'José');
    await start(tester, [alex, formatted, visible]);

    final screen = tester.widget<SignedInScreen>(
      find.byType(SignedInScreen, skipOffstage: false),
    );
    final choices = screen.accountChoices;
    final duplicate = choices.singleWhere(
      (choice) => choice.accountKey == formatted.record.accountKey,
    );
    final legitimate = choices.singleWhere(
      (choice) => choice.accountKey == visible.record.accountKey,
    );
    expect(duplicate.label, label('Alex'));
    expect(duplicate.onSelected, isNull);
    expect(duplicate.explanation, contains('cannot be distinguished'));
    expect(legitimate.label, label('José'));
    expect(legitimate.onSelected, isNotNull);

    await picker(tester);
    expect(accountRow(label('Alex')), findsOneWidget);
    expect(accountRow(label('José')).hitTestable(), findsOneWidget);
    final visibleText =
        '${find.byType(Text).evaluate().map((e) => (e.widget as Text).data ?? '').join('\\n')}\\n${semanticsText(tester)}';
    expect(visibleText, contains('José'));
    for (final invisible in ['\u200E', '\u2066', '\u200B', '\uFEFF']) {
      expect(visibleText, isNot(contains(invisible)));
    }
    expect(find.textContaining('cannot be distinguished'), findsOneWidget);
  });

  testWidgets('canonical_name_equivalents_without_email_stay_ambiguous', (
    tester,
  ) async {
    final composed = account('jose-composed', name: 'Jos\u00e9');
    final decomposed = account('jose-decomposed', name: 'Jose\u0301');
    await start(tester, [composed, decomposed]);

    final choice = tester
        .widget<SignedInScreen>(
          find.byType(SignedInScreen, skipOffstage: false),
        )
        .accountChoices
        .single;
    expect(choice.label, label('Jose\u0301'));
    expect(choice.onSelected, isNull);
    expect(choice.explanation, contains('cannot be distinguished'));
  });

  testWidgets('a_shared_email_is_not_shown_to_disambiguate_a_pair', (
    tester,
  ) async {
    final current = account(
      'shared-current',
      name: 'Alex',
      email: 'shared@example.org',
    );
    final other = account(
      'shared-other',
      name: 'Alex',
      email: 'shared@example.org',
    );
    await start(tester, [current, other]);

    final choice = tester
        .widget<SignedInScreen>(
          find.byType(SignedInScreen, skipOffstage: false),
        )
        .accountChoices
        .single;
    expect(choice.label, label('Alex'));
    expect(choice.onSelected, isNull);
    expect(choice.explanation, contains('cannot be distinguished'));

    await picker(tester);
    final rendered =
        '${find.byType(Text).evaluate().map((e) => (e.widget as Text).data ?? '').join('\n')}\n${semanticsText(tester)}';
    expect(rendered, isNot(contains('shared@example.org')));
  });

  testWidgets('only_a_unique_email_is_shown_in_a_multi_account_group', (
    tester,
  ) async {
    final current = account(
      'group-current',
      name: 'Alex',
      email: 'jos\u00e9@example.org',
    );
    final shared = account(
      'group-shared',
      name: 'Alex',
      email: 'jose\u0301@example.org',
    );
    final unique = account(
      'group-unique',
      name: 'Alex',
      email: 'alex.unique@example.org',
    );
    await start(tester, [current, shared, unique]);

    final choices = tester
        .widget<SignedInScreen>(
          find.byType(SignedInScreen, skipOffstage: false),
        )
        .accountChoices;
    final sharedChoice = choices.singleWhere(
      (choice) => choice.accountKey == shared.record.accountKey,
    );
    final uniqueChoice = choices.singleWhere(
      (choice) => choice.accountKey == unique.record.accountKey,
    );
    expect(sharedChoice.label, label('Alex'));
    expect(sharedChoice.onSelected, isNull);
    expect(uniqueChoice.label, label('Alex (alex.unique@example.org)'));
    expect(uniqueChoice.onSelected, isNotNull);

    await picker(tester);
    final rendered =
        '${find.byType(Text).evaluate().map((e) => (e.widget as Text).data ?? '').join('\n')}\n${semanticsText(tester)}';
    expect(rendered, contains('alex.unique@example.org'));
    expect(rendered, isNot(contains('jos\u00e9@example.org')));
    expect(rendered, isNot(contains('jose\u0301@example.org')));
    expect(find.textContaining('cannot be distinguished'), findsOneWidget);
  });

  testWidgets('revalidation_uses_the_fresh_current_record_for_name_groups', (
    tester,
  ) async {
    await pair(tester);
    final maria = account('maria', name: 'Maria');
    final jose = account('jose', name: 'Jos\u00e9');
    final gate = Completer<void>();
    final started = Completer<void>();
    await start(tester, [maria, jose], gate: gate, freshStarted: started);
    final before = selectionFile().readAsStringSync();

    await picker(tester);
    await tester.tap(accountRow(label('Jos\u00e9')));
    await revalidationStarted(tester, started);
    final freshMaria = withRecord(maria, name: 'Jose\u0301');
    restored.result = RestoreResult(
      sessions: [jose],
      unavailable: [
        UnavailableAccount(
          freshMaria.record,
          UnavailableReason.keystoreUnavailable,
        ),
      ],
    );
    restored.targetFreshResult = RestoreResult(sessions: [jose]);
    gate.complete();
    await finishRestore(
      tester,
      done: () => find
          .textContaining("isn't available to switch")
          .evaluate()
          .isNotEmpty,
    );

    expect(find.bySemanticsLabel('Account, Maria'), findsOneWidget);
    expect(selectionFile().readAsStringSync(), before);
    expect(writes, 0);
    await picker(tester);
    final choice = tester
        .widget<SignedInScreen>(
          find.byType(SignedInScreen, skipOffstage: false),
        )
        .accountChoices
        .single;
    expect(choice.accountKey, jose.record.accountKey);
    expect(choice.label, label('Jos\u00e9'));
    expect(choice.onSelected, isNull);
    expect(choice.explanation, contains('cannot be distinguished'));
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
  });

  testWidgets('revalidation_uses_newly_shared_emails_for_disambiguation', (
    tester,
  ) async {
    await pair(tester);
    final current = account(
      'email-current',
      name: 'Alex',
      email: 'alex.current@example.org',
    );
    final target = account(
      'email-target',
      name: 'Alex',
      email: 'alex.target@example.org',
    );
    final gate = Completer<void>();
    final started = Completer<void>();
    await start(tester, [current, target], gate: gate, freshStarted: started);
    final before = selectionFile().readAsStringSync();

    await picker(tester);
    await tester.tap(accountRow(label('Alex (alex.target@example.org)')));
    await revalidationStarted(tester, started);
    final freshEmail = 'alex.shared@example.org';
    final freshCurrent = withRecord(current, email: freshEmail);
    final freshTarget = withRecord(target, email: freshEmail);
    restored.result = RestoreResult(
      sessions: [freshTarget],
      signedOut: [freshCurrent.record],
    );
    restored.targetFreshResult = RestoreResult(sessions: [freshTarget]);
    gate.complete();
    await finishRestore(
      tester,
      done: () => find
          .textContaining("isn't available to switch")
          .evaluate()
          .isNotEmpty,
    );

    expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    expect(selectionFile().readAsStringSync(), before);
    expect(writes, 0);
    await picker(tester);
    final screen = tester.widget<SignedInScreen>(
      find.byType(SignedInScreen, skipOffstage: false),
    );
    final choice = screen.accountChoices.single;
    expect(choice.accountKey, target.record.accountKey);
    expect(choice.label, label('Alex'));
    expect(choice.onSelected, isNull);
    expect(choice.explanation, contains('cannot be distinguished'));
    final rendered =
        '${find.byType(Text).evaluate().map((e) => (e.widget as Text).data ?? '').join('\n')}\n${semanticsText(tester)}';
    expect(rendered, isNot(contains(freshEmail)));
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
  });

  testWidgets('a_changed_label_requires_a_fresh_deliberate_choice', (
    tester,
  ) async {
    final [alex, bea] = await pair(tester);
    final gate = Completer<void>();
    final started = Completer<void>();
    await start(tester, [alex, bea], gate: gate, freshStarted: started);
    final before = selectionFile().readAsStringSync();

    await picker(tester);
    await tester.tap(accountRow(label('Bea', _second)));
    await revalidationStarted(tester, started);
    final casey = withRecord(bea, name: 'Casey');
    restored.result = RestoreResult(sessions: [alex, casey]);
    restored.targetFreshResult = RestoreResult(sessions: [casey]);
    gate.complete();
    await finishRestore(
      tester,
      done: () => find
          .text('This account changed while the picker was open. Choose again.')
          .evaluate()
          .isNotEmpty,
    );

    expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    expect(selectionFile().readAsStringSync(), before);
    expect(writes, 0);
    expect(
      find.text(
        'This account changed while the picker was open. Choose again.',
      ),
      findsOneWidget,
    );
    await picker(tester);
    final refreshed = tester
        .widget<SignedInScreen>(
          find.byType(SignedInScreen, skipOffstage: false),
        )
        .accountChoices
        .single;
    expect(refreshed.accountKey, bea.record.accountKey);
    expect(refreshed.label, label('Casey', _second));
    expect(refreshed.onSelected, isNotNull);

    await tester.tap(accountRow(label('Casey', _second)));
    await finishRestore(
      tester,
      done: () => find.bySemanticsLabel('Account, Casey').evaluate().isNotEmpty,
    );
    await elapse(tester);
    expect(find.bySemanticsLabel('Account, Casey'), findsOneWidget);
    expect(stored()['account'], bea.record.accountKey);
    expect(writes, 1);
  });

  testWidgets('generated_email_suffix_collision_stays_ambiguous', (
    tester,
  ) async {
    await pair(tester);
    final literalCurrent = account(
      'literal-current',
      name: 'Alex (alex.one@example.org)',
    );
    final generated = account(
      'generated',
      name: 'Alex',
      email: 'alex.one@example.org',
    );
    final otherGenerated = account(
      'other-generated',
      name: 'Alex',
      email: 'alex.two@example.org',
    );
    await start(tester, [literalCurrent, generated, otherGenerated]);

    final choices = tester
        .widget<SignedInScreen>(
          find.byType(SignedInScreen, skipOffstage: false),
        )
        .accountChoices;
    final collided = choices.singleWhere(
      (choice) => choice.accountKey == generated.record.accountKey,
    );
    final distinct = choices.singleWhere(
      (choice) => choice.accountKey == otherGenerated.record.accountKey,
    );
    expect(collided.label, label('Alex'));
    expect(collided.onSelected, isNull);
    expect(collided.explanation, contains('cannot be distinguished'));
    expect(distinct.label, label('Alex (alex.two@example.org)'));
    expect(distinct.onSelected, isNotNull);

    final literalCurrentSemantics = semanticsText(tester);
    expect(
      find.bySemanticsLabel('Account, Alex (alex.one@example.org)'),
      findsOneWidget,
    );
    await picker(tester);
    expect(accountRow(label('Alex (alex.one@example.org)')), findsNothing);
    final generatedTile = find.descendant(
      of: accountRow(label('Alex')),
      matching: find.byType(ListTile),
    );
    expect(tester.widget<ListTile>(generatedTile).enabled, isFalse);
    expect(
      tester.getSemantics(generatedTile).toStringDeep(),
      isNot(contains('alex.one@example.org')),
    );
    expect(
      accountRow(label('Alex (alex.two@example.org)')).hitTestable(),
      findsOneWidget,
    );
    expect(
      literalCurrentSemantics,
      contains('Account, Alex (alex.one@example.org)'),
    );
  });

  testWidgets(
    'generated_email_suffix_collision_with_literal_row_is_ambiguous',
    (tester) async {
      await pair(tester);
      final current = account('literal-row-current', name: 'Current');
      final generated = account(
        'literal-row-generated',
        name: 'Alex',
        email: 'alex.literal@example.org',
      );
      final otherGenerated = account(
        'literal-row-other-generated',
        name: 'Alex',
        email: 'alex.other@example.org',
      );
      final literal = account(
        'literal-row',
        name: 'Alex (alex.literal@example.org)',
      );
      await start(tester, [current, generated, otherGenerated, literal]);

      final choices = tester
          .widget<SignedInScreen>(
            find.byType(SignedInScreen, skipOffstage: false),
          )
          .accountChoices;
      final collided = choices.singleWhere(
        (choice) => choice.accountKey == generated.record.accountKey,
      );
      final literalChoice = choices.singleWhere(
        (choice) => choice.accountKey == literal.record.accountKey,
      );
      final distinct = choices.singleWhere(
        (choice) => choice.accountKey == otherGenerated.record.accountKey,
      );
      expect(collided.label, label('Alex'));
      expect(collided.onSelected, isNull);
      expect(collided.explanation, contains('cannot be distinguished'));
      expect(literalChoice.label, label('Alex (alex.literal@example.org)'));
      expect(literalChoice.onSelected, isNull);
      expect(literalChoice.explanation, contains('cannot be distinguished'));
      expect(distinct.onSelected, isNotNull);

      await picker(tester);
      final generatedTile = find.descendant(
        of: accountRow(label('Alex')),
        matching: find.byType(ListTile),
      );
      final literalTile = find.descendant(
        of: accountRow(label('Alex (alex.literal@example.org)')),
        matching: find.byType(ListTile),
      );
      expect(tester.widget<ListTile>(generatedTile).enabled, isFalse);
      expect(tester.widget<ListTile>(literalTile).enabled, isFalse);
      expect(
        accountRow(label('Alex (alex.literal@example.org)')),
        findsOneWidget,
      );
      final generatedSemantics = tester
          .getSemantics(generatedTile)
          .toStringDeep();
      expect(generatedSemantics, isNot(contains('alex.literal@example.org')));
      expect(
        tester.getSemantics(literalTile).toStringDeep(),
        contains('alex.literal@example.org'),
      );
    },
  );

  testWidgets('generated_email_suffix_cascades_are_removed_until_stable', (
    tester,
  ) async {
    await pair(tester);
    final current = account('cascade-current', name: 'Alex');
    final withA = account('cascade-a', name: 'Alex', email: 'a@example.org');
    final withB = account(
      'cascade-b',
      name: 'Alex (a@example.org)',
      email: 'b@example.org',
    );
    final withC = account(
      'cascade-c',
      name: 'Alex (a@example.org)',
      email: 'c@example.org',
    );
    final literal = account(
      'cascade-literal',
      name: 'Alex (a@example.org) (b@example.org)',
    );
    await start(tester, [current, withA, withB, withC, literal]);

    final choices = tester
        .widget<SignedInScreen>(
          find.byType(SignedInScreen, skipOffstage: false),
        )
        .accountChoices;
    final choiceA = choices.singleWhere(
      (choice) => choice.accountKey == withA.record.accountKey,
    );
    final choiceB = choices.singleWhere(
      (choice) => choice.accountKey == withB.record.accountKey,
    );
    final choiceC = choices.singleWhere(
      (choice) => choice.accountKey == withC.record.accountKey,
    );
    final literalChoice = choices.singleWhere(
      (choice) => choice.accountKey == literal.record.accountKey,
    );
    expect(choiceA.label, label('Alex'));
    expect(choiceA.onSelected, isNull);
    expect(choiceB.label, label('Alex (a@example.org)'));
    expect(choiceB.onSelected, isNull);
    expect(choiceC.label, label('Alex (a@example.org) (c@example.org)'));
    expect(choiceC.onSelected, isNotNull);
    expect(literalChoice.label, label('Alex (a@example.org) (b@example.org)'));
    expect(literalChoice.onSelected, isNull);

    await picker(tester);
    for (final (labelText, hidden) in [
      (label('Alex'), 'a@example.org'),
      (label('Alex (a@example.org)'), 'b@example.org'),
    ]) {
      final tile = find.descendant(
        of: accountRow(labelText),
        matching: find.byType(ListTile),
      );
      expect(tester.widget<ListTile>(tile).enabled, isFalse);
      expect(tester.getSemantics(tile).toStringDeep(), isNot(contains(hidden)));
    }
    expect(
      accountRow(label('Alex (a@example.org) (c@example.org)')).hitTestable(),
      findsOneWidget,
    );
    expect(
      accountRow(label('Alex (a@example.org) (b@example.org)')),
      findsOneWidget,
    );
  });

  testWidgets('email_disambiguation_privacy_and_compact_accessibility', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(640, 1280);
    tester.view.devicePixelRatio = 2;
    tester.view.viewPadding = const FakeViewPadding(top: 160, bottom: 56);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    final semantics = tester.ensureSemantics();
    await pair(tester);
    final alex = account(
      'SECRET_ACCOUNT_CURRENT',
      name: 'Alex',
      email: 'alex-one@example.org',
      household: 'stube:identity:household:SECRET_HOUSEHOLD',
      rawServer: 'https://uri-user:uri-password@home.example.org/private-path?access_token=query-token#fragment-token',
    );
    final other = account(
      'SECRET_ACCOUNT_OTHER',
      name: 'Alex',
      email: 'alex-two@example.org',
    );
    final duplicate = account(
      'duplicate',
      name: 'Al\u200Eex',
      email: 'alex-one@example.org',
    );
    final bea = account(
      'bea',
      origin: _second,
      name: 'Bea',
      email: 'bea@example.org',
    );
    final many = [
      for (var i = 0; i < 10; i++)
        account(
          'member-$i',
          origin: _second,
          name: 'Member $i',
          email: 'member$i@example.org',
        ),
    ];
    await start(tester, [alex, other, duplicate, bea, ...many]);
    final mainText = find
        .byType(Text)
        .evaluate()
        .map((e) => (e.widget as Text).data ?? '')
        .join('\n');
    final mainSemantics = semanticsText(tester);
    await picker(tester);

    final distinct = label('Alex (alex-two@example.org)');
    final ambiguous = label('Alex');
    final explanation =
        'This account looks like another saved account and cannot be distinguished.';
    final sheet = find.byType(Scrollable).last;
    await tester.ensureVisible(accountRow(distinct));
    await tester.pumpAndSettle();
    expect(accountRow(distinct).hitTestable(), findsOneWidget);
    for (final choice in [distinct, ambiguous, label('Bea', _second)]) {
      await tester.scrollUntilVisible(
        accountRow(choice),
        80,
        scrollable: sheet,
      );
      await tester.ensureVisible(accountRow(choice));
      await tester.pumpAndSettle();
      expect(accountRow(choice), findsOneWidget);
      if (choice != ambiguous) {
        expect(accountRow(choice).hitTestable(), findsOneWidget);
      } else {
        await tester.ensureVisible(find.textContaining(explanation));
        await tester.pumpAndSettle();
        expect(semanticsText(tester), contains('cannot be'));
      }
      expect(
        tester
            .getSize(
              find.descendant(
                of: accountRow(choice),
                matching: find.byType(ListTile),
              ),
            )
            .height,
        greaterThanOrEqualTo(48),
      );
    }
    final cancel = find.byType(BackButton);
    for (var i = 0; i < 5 && cancel.evaluate().isEmpty; i++) {
      await tester.drag(sheet, const Offset(0, -400));
      await tester.pumpAndSettle();
    }
    expect(cancel.hitTestable(), findsOneWidget);
    expect(tester.getSize(cancel).height, greaterThanOrEqualTo(48));
    expect(tester.getRect(cancel).bottom, lessThanOrEqualTo(612));
    expect(find.text('bea@example.org'), findsNothing);
    expect(find.text('alex-one@example.org'), findsNothing);
    expect(tester.takeException(), isNull);
    expect(
      tester.getSize(find.byTooltip('Account', skipOffstage: false)).height,
      greaterThanOrEqualTo(48),
    );
    final allText =
        '$mainText\n${find.byType(Text).evaluate().map((e) => (e.widget as Text).data ?? '').join('\n')}';
    final spoken = semanticsText(tester);
    final visible = '$allText\n$mainSemantics\n$spoken';
    expect(
      visible,
      isNot(
        contains(
          RegExp(
            [
              'uri-user',
              'uri-password',
              'private-path',
              'query-token',
              'fragment-token',
              'SECRET_ACCOUNT_CURRENT',
              'SECRET_ACCOUNT_OTHER',
              'stube:identity:household:SECRET_HOUSEHOLD',
              'SECRET_HOUSEHOLD',
            ].join('|'),
          ),
        ),
      ),
    );
    expect(mainSemantics, contains('Account, Alex'));
    // The address is said as a person types it, without https.
    expect(spoken, contains(Uri.parse(home).host));
    expect(spoken, contains('This account looks like another saved account'));
    semantics.dispose();
  });

  testWidgets('photos_sign_out_cancels_on_cancel_and_back', (tester) async {
    final [alex, bea] = await pair(tester);
    await start(tester, [alex, bea], pendingServer: _second);
    final selection = selectionFile().readAsStringSync();
    final files = phone.files();
    final secrets = Map<String, String>.of(phone.secrets.values);

    await accountMenu(tester);
    await tester.ensureVisible(find.widgetWithText(ListTile, 'Sign out'));
    await tester.pump();
    await tester.tap(find.widgetWithText(ListTile, 'Sign out'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(TextButton, 'Cancel'));
    await tester.pumpAndSettle();
    await accountMenu(tester);
    await tester.ensureVisible(find.widgetWithText(ListTile, 'Sign out'));
    await tester.pump();
    await tester.tap(find.widgetWithText(ListTile, 'Sign out'));
    await tester.pumpAndSettle();
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    await closeSettings(tester);

    expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    expect(selectionFile().readAsStringSync(), selection);
    expect(phone.files(), files);
    expect(phone.secrets.values, secrets);
  });

  testWidgets('photos_sign_out_records_choice_before_cleanup_and_restores_it', (
    tester,
  ) async {
    final [alex, bea] = await pair(tester);
    final markerWritten = Completer<void>();
    final allowMarker = Completer<void>();
    await start(
      tester,
      [alex, bea],
      pendingServer: _second,
      markerWritten: markerWritten,
      allowMarkerWrite: allowMarker,
    );
    final durable = AccountDirectories(phone.accounts)
        .durableFor(Uri.parse(home), subject);
    final ledger = File('${durable.path}/ledger.json')
      ..createSync(recursive: true)
      ..writeAsStringSync('keep');
    final secrets = Map<String, String>.of(phone.secrets.values);
    await confirmSignOut(tester);
    await settle(tester, done: () => markerWritten.isCompleted);

    expect(stored()['signOutRecovery'], isNotNull);
    expect(phone.secrets.values, secrets);
    expect(phone.accountsFile.readAsStringSync(), contains('alex'));
    allowMarker.complete();
    await settle(
      tester,
      done: () =>
          find.textContaining('Choose an account').evaluate().isNotEmpty,
    );
    expect(find.bySemanticsLabel('Account, Alex'), findsNothing);
    expect(
      phone.accountsFile.readAsStringSync(),
      isNot(contains('account:alex')),
    );
    expect(ledger.readAsStringSync(), 'keep');
    expect(stored()['pendingServer'], _second);

    await tester.pumpWidget(const SizedBox());
    await start(tester, [bea], preserveSelection: true);
    expect(find.text('Sign in'), findsOneWidget);
    expect(
      find.textContaining('Stube couldn’t confirm that the session has ended'),
      findsOneWidget,
    );
    expect(find.textContaining('Bea'), findsOneWidget);
    expect(stored()['signOutRecovery'], isNotNull);
    await tester.tap(find.textContaining('Open Bea'));
    await settle(
      tester,
      done: () => find.bySemanticsLabel('Account, Bea').evaluate().isNotEmpty,
    );
    await elapse(tester);
    expect(stored()['account'], bea.record.accountKey);
    expect(stored().containsKey('signOutRecovery'), isFalse);
  });

  testWidgets(
    'photos_sign_out_with_no_other_accounts_offers_reauthentication',
    (tester) async {
      final alex = (await real(
        tester,
        () => phone.seed(servers: [serverAt(home)]),
      ))!;
      await start(tester, [alex]);
      await confirmSignOut(tester);
      await settle(
        tester,
        done: () => find.text('Sign in').evaluate().isNotEmpty,
      );
      expect(find.bySemanticsLabel('Account, Alex'), findsNothing);
      expect(find.text('Sign in'), findsOneWidget);
    },
  );

  testWidgets('blocked_or_live_secret_sign_out_keeps_the_session_and_retries', (
    tester,
  ) async {
    final [alex, _] = await pair(tester);
    await start(tester, [
      alex,
    ], signOutOutcome: const AccountSignOutBlocked(SignOutBlock.accountLocked));
    await confirmSignOut(tester);
    await settle(
      tester,
      done: () => find.textContaining('still signed in').evaluate().isNotEmpty,
    );
    expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    expect(phone.secrets.values, contains(phone.secretKeyOf(subject)));
    expect(stored().containsKey('signOutRecovery'), isFalse);

    restored.signOutOutcome = const AccountSignOutPartial(
      SignOutLeftover.secret,
    );
    await confirmSignOut(tester);
    await settle(
      tester,
      done: () =>
          find.textContaining('couldn\'t safely remove').evaluate().isNotEmpty,
    );
    expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    expect(phone.secrets.values, contains(phone.secretKeyOf(subject)));
    expect(stored().containsKey('signOutRecovery'), isFalse);

    restored.signOutOutcome = const AccountSignOutBlocked(
      SignOutBlock.lockUnavailable,
    );
    await confirmSignOut(tester);
    await settle(
      tester,
      done: () => find
          .textContaining("couldn't verify this account's sign-out state")
          .evaluate()
          .isNotEmpty,
    );
    expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    expect(find.textContaining('This account is busy'), findsNothing);
    expect(stored().containsKey('signOutRecovery'), isFalse);
  });

  testWidgets(
    'partial_sign_out_outcomes_leave_signed_in_route_with_explanation',
    (tester) async {
      final [alex, bea] = await pair(tester);
      for (final (leftover, phrase) in [
        (SignOutLeftover.revokedSecret, 'Stube ended this session'),
        (SignOutLeftover.record, 'removing the account from this phone'),
        (SignOutLeftover.cache, 'copies kept for viewing'),
      ]) {
        await tester.pumpWidget(const SizedBox());
        await start(tester, [
          alex,
          bea,
        ], signOutOutcome: AccountSignOutPartial(leftover));
        await confirmSignOut(tester);
        await settle(
          tester,
          done: () => find.textContaining(phrase).evaluate().isNotEmpty,
        );
        expect(find.bySemanticsLabel('Account, Alex'), findsNothing);
        expect(storedSignOutRecovery()['status'], leftover.name);
        if (leftover == SignOutLeftover.revokedSecret) {
          expect(find.textContaining('Alex on'), findsNothing);
        }
      }
    },
  );

  testWidgets(
    'a_later_sign_out_preserves_an_uncertain_account_when_choice_writes_fail',
    (tester) async {
      final [alex, bea] = await pair(tester);
      await start(
        tester,
        [alex, bea],
        signOutOutcome: const AccountSignOutPartial(
          SignOutLeftover.revokedSecret,
        ),
        failWriteCalls: {2, 3},
      );
      await confirmSignOut(tester);
      await settle(
        tester,
        done: () => find
            .textContaining('Sign-out may not have finished')
            .evaluate()
            .isNotEmpty,
      );
      expect(storedSignOutRecovery()['status'], 'pending');
      expect(find.textContaining('Stube ended this session'), findsNothing);

      await tester.tap(find.textContaining('Open Bea'));
      await settle(
        tester,
        done: () => find.bySemanticsLabel('Account, Bea').evaluate().isNotEmpty,
      );
      expect(
        find.textContaining("couldn't save which account to open"),
        findsOneWidget,
      );
      expect(storedSignOutRecovery()['accountKey'], alex.record.accountKey);

      restored.signOutOutcome = const AccountSignOutPartial(
        SignOutLeftover.revokedSecret,
      );
      await confirmSignOut(tester);
      await settle(
        tester,
        done: () => find
            .textContaining('Stube ended this session')
            .evaluate()
            .isNotEmpty,
      );
      expect(stored()['suppressedAccounts'], contains(alex.record.accountKey));
      expect(storedSignOutRecovery()['accountKey'], bea.record.accountKey);

      await tester.pumpWidget(const SizedBox());
      await start(tester, [alex, bea], preserveSelection: true);
      expect(find.bySemanticsLabel('Account, Alex'), findsNothing);
      expect(find.bySemanticsLabel('Account, Bea'), findsNothing);
      expect(find.textContaining('Open Alex'), findsNothing);
      expect(find.text('Sign in'), findsOneWidget);
      expect(stored()['suppressedAccounts'], contains(alex.record.accountKey));
    },
  );

  testWidgets('an_unpersisted_offline_outcome_keeps_an_interrupted_notice', (
    tester,
  ) async {
    final [alex, _] = await pair(tester);
    await start(
      tester,
      [alex],
      signOutOutcome: const AccountSignedOut(revoked: false),
      failWriteCalls: {2},
    );
    await confirmSignOut(tester);
    await settle(
      tester,
      done: () => find
          .textContaining('Sign-out may not have finished')
          .evaluate()
          .isNotEmpty,
    );

    expect(
      find.textContaining('Stube couldn’t confirm that the session has ended'),
      findsNothing,
    );
    expect(storedSignOutRecovery()['status'], 'pending');
    expect(find.text('Sign in'), findsOneWidget);
  });

  testWidgets(
    'sdk_offline_sign_out_deletes_the_token_and_keeps_a_cold_launch_chooser_when_outcome_write_fails',
    (tester) async {
      final [alex, bea] = await pair(tester);
      var revocationCalls = 0;
      final offline = MockClient((request) async {
        if (request.url.path == '/oauth/revoke') {
          revocationCalls++;
          throw const SocketException('offline');
        }
        return http.Response('{}', 404);
      });
      final servers = [
        serverAt(home, revocation: '$home/oauth/revoke'),
        serverAt(_second),
      ];
      await start(
        tester,
        [alex, bea],
        realRestore: true,
        restoreServers: servers,
        httpClient: offline,
        failWriteCalls: {2},
      );

      await confirmSignOut(tester);
      await settle(
        tester,
        done: () => find
            .textContaining('Sign-out may not have finished')
            .evaluate()
            .isNotEmpty,
      );

      expect(revocationCalls, 1);
      expect(
        phone.secrets.values.containsKey(
          phone.secretKeyOf(alex.record.accountId),
        ),
        isFalse,
      );
      expect(storedSignOutRecovery()['status'], 'pending');
      expect(
        find.textContaining(
          'Stube couldn’t confirm that the session has ended',
        ),
        findsNothing,
      );

      await tester.pumpWidget(const SizedBox());
      await start(
        tester,
        [alex, bea],
        preserveSelection: true,
        realRestore: true,
        restoreServers: servers,
        httpClient: offline,
      );

      expect(find.bySemanticsLabel('Account, Alex'), findsNothing);
      expect(
        find.textContaining('Sign-out may not have finished'),
        findsOneWidget,
      );
      expect(find.textContaining('Open Bea'), findsOneWidget);
    },
  );

  testWidgets(
    'safe_sign_out_rollbacks_restore_the_previous_chooser_after_a_failed_open',
    (tester) async {
      final [alex, bea] = await pair(tester);
      final outcomes = <(SignOutOutcome, String)>[
        (
          const AccountSignOutBlocked(SignOutBlock.accountLocked),
          'This account is busy',
        ),
        (
          const AccountSignOutPartial(SignOutLeftover.secret),
          'couldn’t safely remove the saved sign-in',
        ),
      ];
      for (final (outcome, notice) in outcomes) {
        await tester.pumpWidget(const SizedBox());
        selectionFile().writeAsStringSync(
          jsonEncode({
            'account': alex.record.accountKey,
            'pendingServer': _second,
            'signOutRecovery': {
              'accountKey': alex.record.accountKey,
              'server': home,
              'status': SignOutRecoveryStatus.completed.name,
            },
          }),
        );
        await start(
          tester,
          [alex, bea],
          preserveSelection: true,
          failWriteCalls: {1},
          signOutOutcome: outcome,
        );

        await tester.tap(find.textContaining('Open Bea'));
        await settle(
          tester,
          done: () =>
              find.bySemanticsLabel('Account, Bea').evaluate().isNotEmpty,
        );
        expect(
          find.textContaining("couldn't save which account to open"),
          findsOneWidget,
        );

        await confirmSignOut(tester);
        await settle(
          tester,
          done: () => find.textContaining(notice).evaluate().isNotEmpty,
        );
        expect(storedSignOutRecovery()['accountKey'], alex.record.accountKey);
        expect(storedSignOutRecovery()['status'], 'completed');

        await tester.pumpWidget(const SizedBox());
        await start(tester, [bea], preserveSelection: true);
        expect(find.bySemanticsLabel('Account, Bea'), findsNothing);
        expect(find.textContaining('Open Bea'), findsOneWidget);
        expect(storedSignOutRecovery()['accountKey'], alex.record.accountKey);
      }
    },
  );

  testWidgets('abandoning_sign_out_before_cleanup_restores_the_prior_chooser', (
    tester,
  ) async {
    final [alex, bea] = await pair(tester);
    selectionFile().writeAsStringSync(
      jsonEncode({
        'account': alex.record.accountKey,
        'pendingServer': _second,
        'signOutRecovery': {
          'accountKey': alex.record.accountKey,
          'server': home,
          'status': SignOutRecoveryStatus.completed.name,
        },
      }),
    );
    final markerWritten = Completer<void>();
    final allowMarkerWrite = Completer<void>();
    await start(
      tester,
      [alex, bea],
      preserveSelection: true,
      failWriteCalls: {1},
      markerWritten: markerWritten,
      allowMarkerWrite: allowMarkerWrite,
    );
    await tester.tap(find.textContaining('Open Bea'));
    await settle(
      tester,
      done: () => find.bySemanticsLabel('Account, Bea').evaluate().isNotEmpty,
    );
    await confirmSignOut(tester);
    await settle(
      tester,
      done: () =>
          markerWritten.isCompleted &&
          storedSignOutRecovery()['accountKey'] == bea.record.accountKey,
    );
    expect(storedSignOutRecovery()['accountKey'], bea.record.accountKey);

    await tester.pumpWidget(const SizedBox());
    allowMarkerWrite.complete();
    await settle(
      tester,
      done: () =>
          storedSignOutRecovery()['accountKey'] == alex.record.accountKey &&
          restored.signOutCalls == 0,
    );

    await start(tester, [bea], preserveSelection: true);
    expect(find.bySemanticsLabel('Account, Bea'), findsNothing);
    expect(find.textContaining('Open Bea'), findsOneWidget);
  });

  testWidgets(
    'replacement_root_selection_wins_while_disposed_root_waits_after_marker_write',
    (tester) async {
      final [alex, bea] = await pair(tester);
      final markerWritten = Completer<void>();
      final allowMarkerWrite = Completer<void>();
      await start(
        tester,
        [alex, bea],
        selectedAccount: bea.record.accountKey,
        markerWritten: markerWritten,
        allowMarkerWrite: allowMarkerWrite,
      );
      final oldSessions = restored;
      expect(find.bySemanticsLabel('Account, Bea'), findsOneWidget);
      await accountMenu(tester);
      expect(find.widgetWithText(ListTile, 'Sign out'), findsOneWidget);

      await accountMenu(tester);
      await tester.ensureVisible(find.widgetWithText(ListTile, 'Sign out'));
      await tester.pump();
      await tester.tap(find.widgetWithText(ListTile, 'Sign out'));
      await tester.pumpAndSettle();
      expect(find.textContaining('aren’t sent twice'), findsOneWidget);
      await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
      await tester.pump();
      await settle(
        tester,
        done: () =>
            markerWritten.isCompleted ||
            find
                .textContaining("Couldn't save the next account choice")
                .evaluate()
                .isNotEmpty,
      );
      expect(
        markerWritten.isCompleted,
        isTrue,
        reason:
            'writes=$writes; ${find.textContaining("Couldn't save the next account choice").evaluate()}',
      );
      expect(storedSignOutRecovery()['accountKey'], bea.record.accountKey);

      await tester.pumpWidget(const SizedBox());
      final alexWritten = Completer<void>();
      final selectionLogs = <String>[];
      await start(
        tester,
        [alex, bea],
        preserveSelection: true,
        selectionLogs: selectionLogs,
        selectionAfterWrite: (file, contents) async {
          final selection = jsonDecode(contents) as Map<String, dynamic>;
          if (selection['account'] == alex.record.accountKey) {
            alexWritten.complete();
          }
        },
      );
      expect(find.textContaining('Open Alex'), findsOneWidget);
      final alexButton = tester.widget<TextButton>(
        find.ancestor(
          of: find.textContaining('Open Alex'),
          matching: find.byType(TextButton),
        ),
      );
      expect(alexButton.onPressed, isNotNull);
      await tester.tap(find.textContaining('Open Alex'));
      await settle(
        tester,
        done: () =>
            find.bySemanticsLabel('Account, Alex').evaluate().isNotEmpty,
      );
      await settle(
        tester,
        done: () => alexWritten.isCompleted || selectionLogs.isNotEmpty,
      );
      expect(alexWritten.isCompleted, isTrue, reason: 'logs=$selectionLogs');
      expect(
        stored()['account'],
        alex.record.accountKey,
        reason: 'writes=$writes logs=$selectionLogs',
      );
      expect(stored()['signOutRecovery'], isNull);
      expect(stored()['suppressedAccounts'], [bea.record.accountKey]);

      allowMarkerWrite.complete();
      await settle(tester);

      expect(stored()['account'], alex.record.accountKey);
      expect(stored()['signOutRecovery'], isNull);
      expect(stored()['suppressedAccounts'], [bea.record.accountKey]);
      expect(oldSessions.signOutCalls, 0);
    },
  );

  testWidgets(
    'sign_out_confirmation_scrolls_and_keeps_both_actions_reachable',
    (tester) async {
      tester.view.physicalSize = const Size(640, 1280);
      tester.view.devicePixelRatio = 2;
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.view.reset);
      addTearDown(tester.platformDispatcher.clearAllTestValues);
      final accounts = await pair(tester);
      await start(tester, accounts);

      await accountMenu(tester);
      await tester.ensureVisible(find.widgetWithText(ListTile, 'Sign out'));
      await tester.pump();
      await tester.tap(find.widgetWithText(ListTile, 'Sign out'));
      await tester.pumpAndSettle();
      final backup = find.textContaining('aren’t sent twice.');
      expect(backup, findsOneWidget);
      final dialogScroll = find.descendant(
        of: find.byType(AlertDialog),
        matching: find.byType(Scrollable),
      );
      await tester.drag(dialogScroll, const Offset(0, -3000));
      await tester.pumpAndSettle();

      // The last paragraph is taller than the dialog at this scale, so its
      // end, not its middle, is what has to be reachable: it rests above the
      // actions.
      expect(
        tester.getRect(backup).bottom,
        lessThanOrEqualTo(
          tester.getRect(find.widgetWithText(FilledButton, 'Sign out')).top,
        ),
      );
      expect(
        find.widgetWithText(TextButton, 'Cancel').hitTestable(),
        findsOneWidget,
      );
      expect(
        find.widgetWithText(FilledButton, 'Sign out').hitTestable(),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'a_reauthenticated_account_is_available_after_a_later_selection_save',
    (tester) async {
      final [alex, bea] = await pair(tester);
      var failWrites = false;
      final selection = AccountSelection(
        selectionFile(),
        writeFile: (file, contents) async {
          if (failWrites) throw const SelectionWriteException();
          await file.writeAsString(contents);
        },
      );
      await real(tester, selection.load);
      final attempt = await real(
        tester,
        () => selection.beginSignOut(alex.record.accountKey, home),
      );
      await real(tester, () => selection.recordRevokedSignOut(attempt));

      failWrites = true;
      await real(
        tester,
        () => expectLater(
          selection.selectAfterSignIn(alex.record.accountKey),
          throwsA(isA<SelectionWriteException>()),
        ),
      );
      failWrites = false;
      await real(tester, () => selection.select(bea.record.accountKey));

      await start(tester, [alex, bea], preserveSelection: true);
      expect(find.bySemanticsLabel('Account, Bea'), findsOneWidget);
      await picker(tester);
      expect(accountRow(label('Alex')), findsOneWidget);
    },
  );

  testWidgets(
    'late_bea_revocation_keeps_alex_marker_and_restores_truthful_bea_chooser',
    (tester) async {
      final [alex, bea] = await pair(tester);
      final sdkStarted = Completer<void>();
      final allowSdkOutcome = Completer<void>();
      final beaOutcomeWritten = Completer<void>();
      await start(
        tester,
        [alex, bea],
        selectedAccount: bea.record.accountKey,
        signOutOutcome: const AccountSignOutPartial(
          SignOutLeftover.revokedSecret,
        ),
        signOutStarted: sdkStarted,
        allowSignOut: allowSdkOutcome,
        selectionAfterWrite: (file, contents) async {
          final selection = jsonDecode(contents) as Map<String, dynamic>;
          final recovery =
              selection['signOutRecovery'] as Map<String, dynamic>?;
          if (recovery?['accountKey'] == alex.record.accountKey &&
              (selection['revokedAccounts'] as List?)?.contains(
                    bea.record.accountKey,
                  ) ==
                  true) {
            beaOutcomeWritten.complete();
          }
        },
      );
      final oldSessions = restored;
      await confirmSignOut(tester);
      await settle(tester, done: () => sdkStarted.isCompleted);
      expect(oldSessions.signOutCalls, 1);

      await tester.pumpWidget(const SizedBox());
      final replacement = AccountSelection(selectionFile());
      final alexAttempt = await real(
        tester,
        () => replacement.beginSignOut(alex.record.accountKey, home),
      );
      await start(tester, [alex, bea], preserveSelection: true);
      expect(find.textContaining('Open Bea'), findsNothing);
      expect(find.bySemanticsLabel('Account, Alex'), findsNothing);

      allowSdkOutcome.complete();
      await real(
        tester,
        () => beaOutcomeWritten.future.timeout(const Duration(seconds: 3)),
      );
      final duringAlex = await real(tester, replacement.load);
      expect(duringAlex.signOutRecovery, alexAttempt.marker);
      expect(duringAlex.suppressedAccounts, {bea.record.accountKey});
      expect(duringAlex.revokedAccounts, {bea.record.accountKey});
      expect(find.textContaining('Open Bea'), findsNothing);
      expect(find.bySemanticsLabel('Account, Bea'), findsNothing);

      expect(
        await real(tester, () => replacement.rollbackSignOut(alexAttempt)),
        isTrue,
      );
      await tester.pumpWidget(const SizedBox());
      await start(tester, [alex, bea], preserveSelection: true);
      expect(find.bySemanticsLabel('Account, Bea'), findsNothing);
      expect(
        find.textContaining(
          'Stube ended this session, but part of the saved sign-in couldn’t be '
          'removed from this phone.',
        ),
        findsOneWidget,
      );
      expect(find.textContaining('Open Bea'), findsNothing);
      expect(storedSignOutRecovery()['accountKey'], bea.record.accountKey);
      expect(storedSignOutRecovery()['status'], 'revokedSecret');
      expect(stored()['suppressedAccounts'], [bea.record.accountKey]);
    },
  );

  testWidgets(
    'a_transient_selection_read_failure_keeps_the_persisted_sign_out_chooser',
    (tester) async {
      final [alex, bea] = await pair(tester);
      selectionFile().writeAsStringSync(
        jsonEncode({
          'account': alex.record.accountKey,
          'pendingServer': _second,
          'signOutRecovery': {
            'accountKey': alex.record.accountKey,
            'server': home,
            'status': SignOutRecoveryStatus.completed.name,
          },
        }),
      );
      final saved = File('${selectionFile().path}.saved');
      selectionFile().renameSync(saved.path);
      Directory(selectionFile().path).createSync();

      await start(tester, [alex, bea], preserveSelection: true);

      expect(find.bySemanticsLabel('Account, Alex'), findsNothing);
      expect(
        find.textContaining("Couldn't read the saved account choice"),
        findsOneWidget,
      );
      final savedBytes = saved.readAsStringSync();
      expect(writes, 0);

      Directory(selectionFile().path).deleteSync();
      saved.renameSync(selectionFile().path);
      await tester.tap(find.text('Try again'));
      await settle(
        tester,
        done: () => find.text('Sign in').evaluate().isNotEmpty,
      );

      expect(find.bySemanticsLabel('Account, Alex'), findsNothing);
      expect(find.textContaining('Open Bea'), findsOneWidget);
      expect(selectionFile().readAsStringSync(), savedBytes);

      await tester.pumpWidget(const SizedBox());
      selectionFile().deleteSync();
      await start(tester, [alex, bea], preserveSelection: true);
      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    },
  );

  testWidgets('missing_or_unknown_sign_out_status_keeps_the_explicit_chooser', (
    tester,
  ) async {
    final [alex, bea] = await pair(tester);
    for (final status in [null, 'newFutureStatus']) {
      await tester.pumpWidget(const SizedBox());
      selectionFile().writeAsStringSync(
        jsonEncode({
          'account': alex.record.accountKey,
          'pendingServer': null,
          'signOutRecovery': {
            'accountKey': alex.record.accountKey,
            'server': home,
            ...?(status == null ? null : {'status': status}),
          },
        }),
      );

      await start(tester, [alex, bea], preserveSelection: true);

      expect(find.bySemanticsLabel('Account, Alex'), findsNothing);
      expect(find.text('Sign in'), findsOneWidget);
      expect(find.textContaining('Open Bea'), findsOneWidget);
    }
  });

  testWidgets(
    'revoked_secret_stays_suppressed_after_opening_another_account_and_relaunch',
    (tester) async {
      final [alex, bea] = await pair(tester);
      await start(
        tester,
        [alex, bea],
        signOutOutcome: const AccountSignOutPartial(
          SignOutLeftover.revokedSecret,
        ),
      );
      await confirmSignOut(tester);
      await settle(
        tester,
        done: () => find
            .textContaining('Stube ended this session')
            .evaluate()
            .isNotEmpty,
      );
      await tester.tap(find.textContaining('Open Bea'));
      await settle(
        tester,
        done: () => find.bySemanticsLabel('Account, Bea').evaluate().isNotEmpty,
      );
      await elapse(tester);
      expect(stored()['signOutRecovery'], isNull);

      await tester.pumpWidget(const SizedBox());
      final cora = account('cora', origin: _third, name: 'Cora');
      await start(tester, [alex, bea, cora], preserveSelection: true);
      expect(find.bySemanticsLabel('Account, Bea'), findsOneWidget);
      await picker(tester);
      expect(accountRow(label('Alex')), findsNothing);
      expect(accountRow(label('Cora', _third)), findsOneWidget);

      await tester.pumpWidget(const SizedBox());
      final stale = stored()..['account'] = alex.record.accountKey;
      selectionFile().writeAsStringSync(jsonEncode(stale));
      await start(tester, [alex, bea, cora], preserveSelection: true);
      expect(find.bySemanticsLabel('Account, Alex'), findsNothing);
      expect(
        find.textContaining('needs a new sign-in before it can be opened'),
        findsOneWidget,
      );
      expect(find.textContaining('Open Bea'), findsOneWidget);
    },
  );

  testWidgets(
    'only_successful_reauthentication_releases_revoked_account_suppression',
    (tester) async {
      final [alex, bea] = await pair(tester);
      final browser = FakeBrowser()..answer = FakeBrowser.close;
      final server = FakeServer(signInKey)..browser = browser;
      await start(
        tester,
        [alex, bea],
        signOutOutcome: const AccountSignOutPartial(
          SignOutLeftover.revokedSecret,
        ),
        httpClient: server.client,
        browser: browser,
      );
      await confirmSignOut(tester);
      await settle(
        tester,
        done: () => find.text('Sign in').evaluate().isNotEmpty,
      );

      await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
      await settle(
        tester,
        done: () => find.text('Sign-in was cancelled.').evaluate().isNotEmpty,
      );
      expect(stored()['suppressedAccounts'], contains(alex.record.accountKey));
      expect(storedSignOutRecovery()['status'], 'revokedSecret');

      browser.answer = FakeBrowser.approve;
      await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
      await settle(
        tester,
        done: () =>
            find.bySemanticsLabel('Account, Alex').evaluate().isNotEmpty,
      );
      await elapse(tester);
      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(stored()['account'], alex.record.accountKey);
      expect(stored().containsKey('suppressedAccounts'), isFalse);
      expect(stored().containsKey('signOutRecovery'), isFalse);
      expect(server.tokenRequests, hasLength(1));
    },
  );

  testWidgets(
    'same_run_reauthentication_does_not_exempt_a_later_revoked_sign_out',
    (tester) async {
      final [alex, bea] = await pair(tester);
      final serverStorage = FileServerStorage(
        File('${phone.root.path}/servers.json'),
      );
      await real(
        tester,
        () => serverStorage.save([
          serverAt(home),
          serverAt(_second),
          serverAt(_third),
        ]),
      );
      final coraResult = await real(
        tester,
        () => phone.sessions().adopt(
          serverAt(_third),
          signedIn(account: 'stube:identity:account:cora', name: 'Cora'),
        ),
      );
      final cora = (coraResult as SessionAdopted).session;

      selectionFile().writeAsStringSync(
        jsonEncode({
          'account': alex.record.accountKey,
          'pendingServer': null,
          'signOutRecovery': {
            'accountKey': alex.record.accountKey,
            'server': home,
            'status': SignOutRecoveryStatus.revokedSecret.name,
          },
          'suppressedAccounts': [alex.record.accountKey],
        }),
      );
      final browser = FakeBrowser();
      final server = FakeServer(signInKey)..browser = browser;
      await start(
        tester,
        [alex, bea, cora],
        preserveSelection: true,
        httpClient: server.client,
        browser: browser,
      );

      await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
      await settle(
        tester,
        done: () =>
            find.bySemanticsLabel('Account, Alex').evaluate().isNotEmpty,
      );
      await elapse(tester);
      expect(stored().containsKey('suppressedAccounts'), isFalse);

      restored.signOutOutcome = const AccountSignOutPartial(
        SignOutLeftover.revokedSecret,
      );
      await confirmSignOut(tester);
      await settle(
        tester,
        done: () => find
            .textContaining('Stube ended this session')
            .evaluate()
            .isNotEmpty,
      );
      await tester.tap(find.textContaining('Open Bea'));
      await settle(
        tester,
        done: () => find.bySemanticsLabel('Account, Bea').evaluate().isNotEmpty,
      );
      await elapse(tester);
      expect(stored()['suppressedAccounts'], contains(alex.record.accountKey));

      await picker(tester);
      expect(accountRow(label('Alex')), findsNothing);
      await tester.tap(accountRow(label('Cora', _third)));
      await finishRestore(
        tester,
        done: () =>
            find.bySemanticsLabel('Account, Cora').evaluate().isNotEmpty,
      );
      expect(stored()['account'], cora.record.accountKey);
      expect(stored()['suppressedAccounts'], contains(alex.record.accountKey));

      await tester.pumpWidget(const SizedBox());
      await start(tester, [alex, bea, cora], preserveSelection: true);
      expect(find.bySemanticsLabel('Account, Cora'), findsOneWidget);
      await picker(tester);
      expect(accountRow(label('Alex')), findsNothing);
      expect(accountRow(label('Bea', _second)), findsOneWidget);
    },
  );

  testWidgets('sign_out_busy_guard_blocks_repeats_and_account_switch', (
    tester,
  ) async {
    final [alex, bea] = await pair(tester);
    final started = Completer<void>();
    final allow = Completer<void>();
    await start(
      tester,
      [alex, bea],
      signOutStarted: started,
      allowSignOut: allow,
    );
    await confirmSignOut(tester);
    await settle(tester, done: () => started.isCompleted);
    expect(restored.signOutCalls, 1);
    expect(
      find.byKey(const ValueKey<String>('photos-settings')),
      findsNothing,
      reason: 'the in-flight sign-out dismisses the account menu',
    );
    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey<String>('photos-settings')),
      findsNothing,
      reason: 'account actions stay blocked while sign-out is in flight',
    );
    expect(restored.signOutCalls, 1);
    expect(restored.signOutCalls, 1);
    allow.complete();
    await settle(
      tester,
      done: () => find
          .textContaining('Stube couldn’t confirm that the session has ended')
          .evaluate()
          .isNotEmpty,
    );
    expect(find.bySemanticsLabel('Account, Alex'), findsNothing);
    expect(find.text('Sign in'), findsOneWidget);
    expect(find.textContaining('Open Bea'), findsOneWidget);
    expect(restored.signOutCalls, 1);
  });

  testWidgets('terminal_album_auth_failure_drains_after_rejected_switch', (
    tester,
  ) async {
    final [alex, bea] = await pair(tester);
    await start(tester, [alex, bea]);
    await picker(tester);
    await tester.tap(accountRow(label('Bea', _second)));
    await revalidationStarted(tester, restored.targetStarted);

    final screen = tester.widget<SignedInScreen>(
      find.byType(SignedInScreen, skipOffstage: false),
    );
    // The sign-in has really ended: no token of it is kept on the phone.
    phone.secrets.values.remove(refreshTokenKey(alex.record.accountKey));
    await real(tester, () => screen.onAuthenticationFailure!(alex));
    expect(restored.signOutCalls, 0);

    restored.targetResult.complete(const RestoreResult(sessions: []));
    await settle(
      tester,
      done: () =>
          restored.signOutCalls == 1 &&
          find.text('Sign in').evaluate().isNotEmpty,
    );
    expect(restored.signOutCalls, 1);
    expect(
      phone.secrets.values.keys,
      isNot(contains(phone.secretKeyOf(alex.record.accountId))),
    );
    expect(
      phone.secrets.values,
      contains(refreshTokenKey(bea.record.accountKey)),
    );
    expect(find.text('Sign in'), findsOneWidget);
    expect(find.textContaining('Open Bea'), findsOneWidget);
  });

  testWidgets('app_root_retry_deadline_follows_account_across_switches', (
    tester,
  ) async {
    final [alex, bea] = await pair(tester);
    final requests = <http.Request>[];
    List<http.Request> albumRequests() => requests
        .where((request) => request.url.path.endsWith('/albums'))
        .toList();
    final client = MockClient((request) async {
      requests.add(request);
      final cursor = request.url.queryParameters['cursor'];
      if (request.url.origin == home) {
        if (cursor == 'next') {
          return http.Response(
            jsonEncode({
              'type': 'urn:stube:problem:rate-limited',
              'title': 'Slow down',
              'status': 429,
            }),
            429,
            headers: {
              'content-type': 'application/problem+json',
              'retry-after': '30',
            },
          );
        }
        return http.Response(
          jsonEncode({
            'items': [
              {
                'count': 1,
                'description': '',
                'id': 'album-alex',
                'role': 'owner',
                'shared': false,
                'title': 'Alex albums',
                'updated_at': '2026-01-01T00:00:00Z',
              },
            ],
            'next_cursor': 'next',
          }),
          200,
          headers: {'content-type': 'application/json'},
        );
      }
      return http.Response(
        jsonEncode({
          'items': [
            {
              'count': 1,
              'description': '',
              'id': 'album-bea',
              'role': 'owner',
              'shared': false,
              'title': 'Bea albums',
              'updated_at': '2026-01-01T00:00:00Z',
            },
          ],
          'next_cursor': null,
        }),
        200,
        headers: {'content-type': 'application/json'},
      );
    });
    await start(
      tester,
      [alex, bea],
      httpClient: client,
      now: tester.binding.clock.now,
    );
    await albums(tester);
    await settle(tester);
    await tester.ensureVisible(find.text('Load more albums'));
    await tester.pump();
    await tester.tap(find.text('Load more albums'));
    await settle(tester);
    expect(find.text('Retry in 30 s'), findsOneWidget);
    expect(albumRequests(), hasLength(2));

    await picker(tester);
    await tester.tap(accountRow(label('Bea', _second)));
    await revalidationStarted(tester, restored.targetStarted);
    restored.targetFreshResult = RestoreResult(sessions: [bea]);
    restored.targetResult.complete(restored.targetFreshResult!);
    await settle(
      tester,
      done: () => find.bySemanticsLabel('Account, Bea').evaluate().isNotEmpty,
    );
    await albums(tester);
    await settle(tester);
    expect(find.text('Bea albums'), findsOneWidget);
    expect(
      albumRequests(),
      hasLength(3),
      reason: 'B is not gated by A’s deadline',
    );

    await picker(tester);
    await tester.tap(accountRow(label('Alex')));
    await revalidationStarted(tester, restored.targetStarted);
    restored.targetFreshResult = RestoreResult(sessions: [alex]);
    restored.targetResult.complete(restored.targetFreshResult!);
    await settle(
      tester,
      done: () => find.bySemanticsLabel('Account, Alex').evaluate().isNotEmpty,
    );
    await albums(tester);
    expect(find.text('Try again later'), findsOneWidget);
    expect(
      albumRequests().where((r) => r.url.host != Uri.parse(_second).host),
      hasLength(2),
      reason: 'A cannot request before expiry',
    );
    // Leaving Settings, a page over the Library, reads B's list once more.
    final before = albumRequests().length;

    await tester.pump(const Duration(seconds: 30));
    await settle(tester);
    expect(albumRequests(), hasLength(before + 1));
    expect(
      albumRequests().last.headers['authorization'],
      'Bearer $accessToken',
    );
    expect(albumRequests().last.url.queryParameters['cursor'], isNull);
    client.close();
  });

  testWidgets('invalid_grant_owner_list_uses_production_app_root_sign_out', (
    tester,
  ) async {
    final [seededAlex, bea] = await pair(tester);
    final tokenClient = MockClient(
      (_) async => http.Response('{"error":"invalid_grant"}', 400),
    );
    final tokens = TokenManager.forAccount(
      server: seededAlex.server.origin,
      accountId: seededAlex.record.accountId,
      secrets: phone.secrets,
      httpClient: tokenClient,
      tokenEndpoint: seededAlex.server.metadata!.tokenEndpoint,
      clientId: 'stube-app-photos',
      lockDirectory: Directory('${phone.accounts.path}/locks'),
    );
    await real(
      tester,
      () => tokens.adopt(
        TokenSet(
          accessToken: 'expired-access',
          refreshToken: 'revoked-refresh',
          expiresAt: DateTime.now().subtract(const Duration(minutes: 1)),
          scopes: const ['photos:read'],
        ),
        SignedInAccount(
          subject: seededAlex.record.accountId,
          sessionId: 'session-revoked-alex',
          household: 'stube:identity:household:home',
        ),
        server: seededAlex.server.origin,
      ),
    );
    final alex = AccountSession(
      record: seededAlex.record,
      server: seededAlex.server,
      tokens: tokens,
    );
    var apiRequests = 0;
    final appClient = MockClient((request) async {
      // The discovery refresh is public and carries no token; only API calls count here.
      if (request.url.path != '/.well-known/stube') apiRequests++;
      return http.Response('{}', 500);
    });
    await start(tester, [alex, bea], httpClient: appClient);
    await albums(tester);
    // Only what the person asks for ends the session; the list that loads by itself does not.
    await tester.tap(find.text('Shared with me'));
    await tester.pump();
    await settle(
      tester,
      done: () => find.text('Sign in').evaluate().isNotEmpty,
    );

    expect(apiRequests, 0);
    expect(tokens.serverConfirmedRevocation, isTrue);
    expect(restored.signOutCalls, 1);
    expect(
      phone.secrets.values,
      contains(refreshTokenKey(bea.record.accountKey)),
    );
    expect(
      phone.secrets.values.keys,
      isNot(contains(refreshTokenKey(alex.record.accountKey))),
    );
    expect(storedSignOutRecovery()['status'], 'completed');
    expect(
      find.textContaining('Signed out on this phone. Choose an account'),
      findsOneWidget,
    );
    await tester.pumpWidget(const SizedBox());
    await start(tester, [bea], preserveSelection: true);
    expect(
      find.textContaining('Signed out on this phone. Choose an account'),
      findsOneWidget,
    );
    tokenClient.close();
    appClient.close();
  });

  testWidgets(
    'confirmed_invalid_grant_with_secret_delete_failure_stays_suppressed_after_relaunch',
    (tester) =>
        checkConfirmedRevocationCleanupFailure(tester, failFollowupRead: false),
  );

  testWidgets(
    'confirmed_invalid_grant_with_followup_secret_read_failure_stays_suppressed_after_relaunch',
    (tester) =>
        checkConfirmedRevocationCleanupFailure(tester, failFollowupRead: true),
  );

  testWidgets(
    'confirmed_invalid_grant_with_blocked_cleanup_does_not_claim_session_is_live',
    (tester) => checkConfirmedRevocationCleanupFailure(
      tester,
      failFollowupRead: false,
      blocked: true,
    ),
  );

  testWidgets('sign_out_identity_guard_rejects_a_replaced_session', (
    tester,
  ) async {
    final [alex, _] = await pair(tester);
    final replacement = withRecord(alex, name: 'Updated Alex');
    expect(isCurrentSignOutSession(alex, alex), isTrue);
    expect(isCurrentSignOutSession(alex, replacement), isFalse);
    expect(isCurrentSignOutSession(alex, null), isFalse);
  });

  testWidgets('sign_out_intent_write_failure_keeps_the_session', (
    tester,
  ) async {
    final [alex, _] = await pair(tester);
    await start(tester, [alex], failWrite: true);
    await confirmSignOut(tester);
    await settle(
      tester,
      done: () =>
          find.textContaining('wasn\'t signed out').evaluate().isNotEmpty,
    );
    expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    expect(phone.secrets.values, contains(phone.secretKeyOf(subject)));
    expect(phone.accountsFile.readAsStringSync(), contains('alex'));
  });
}
