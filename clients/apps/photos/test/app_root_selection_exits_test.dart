import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart' show shownAddress;

import 'support/app_fixture.dart';

const _second = 'https://second.example.org';

/// Sessions whose restore answers what the test scripts.
class _Scripted extends AccountSessions {
  _Scripted(this.result, Directory base, SecretStore secrets)
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
      );

  final RestoreResult result;

  @override
  Future<RestoreResult> restore(List<Server> servers) async => result;
}

final _shownSecond = _second.replaceFirst('https://', '');
final shownHome = home.replaceFirst('https://', '');

void main() {
  late Phone phone;
  late List<String> logged;

  setUp(() async {
    phone = await Phone.create();
    logged = [];
  });
  tearDown(() => phone.dispose());

  File selectionFile() => File('${phone.accounts.path}/selection.json');

  void writeSelection({String? account, String? pending}) {
    phone.accounts.createSync(recursive: true);
    selectionFile().writeAsStringSync(
      jsonEncode({'account': account, 'pendingServer': pending}),
    );
  }

  Map<String, Object?> stored() =>
      jsonDecode(selectionFile().readAsStringSync()) as Map<String, Object?>;

  Map<String, String> accountData() => {
    for (final e in phone.files().entries)
      if (!e.key.endsWith('selection.json') && !e.key.endsWith('servers.json'))
        e.key: e.value,
  };

  /// A signed-in account of [name] on [origin].
  Future<AccountSession> adopt(
    WidgetTester tester,
    String name, {
    String origin = home,
  }) async {
    await real(tester, () => phone.seed(signIn: false));
    final result = await real(
      tester,
      () => phone.sessions().adopt(
        serverAt(origin),
        signedIn(
          account: 'stube:identity:account:${name.toLowerCase()}',
          name: name,
          sid: 'sid-${name.toLowerCase()}',
        ),
      ),
    );
    return (result as SessionAdopted).session;
  }

  AccountRecord record(String name, [String origin = home]) => AccountRecord(
    server: Uri.parse(origin),
    accountId: 'stube:identity:account:${name.toLowerCase()}',
    name: name,
  );

  Future<void> pump(
    WidgetTester tester,
    RestoreResult result, {
    Future<void> Function(File, String)? write,
  }) async {
    await real(
      tester,
      () => phone.seed(
        servers: [serverAt(home), serverAt(_second)],
        signIn: false,
      ),
    );
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(
      StubeApp(
        httpClient: silentNetwork(),
        openStorage: phone.open,
        secrets: phone.secrets,
        lockTimeout: const Duration(milliseconds: 200),
        selectionLog: logged.add,
        selectionWrite: write,
        createSessions: (base) => _Scripted(result, base, phone.secrets),
      ),
    );
    await settle(tester);
  }

  Finder text(String value) => find.text(value);
  // A label too wide for its line breaks at dots and is still read whole.
  Finder button(String label) => find.ancestor(
    of: find.byWidgetPredicate(
      (widget) =>
          widget is Text && (widget.semanticsLabel ?? widget.data) == label,
    ),
    matching: find.byType(TextButton),
  );

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.tap(finder);
    await settle(
      tester,
      done: () => find.byTooltip('Account').evaluate().isNotEmpty,
    );
    await elapse(tester);
  }

  final openAlex = 'Open Alex on $shownHome';
  final openBea = 'Open Bea (already signed in on $_shownSecond)';

  group('a selected account that is not live', () {
    testWidgets('offers_the_live_account_and_only_a_tap_opens_it', (
      tester,
    ) async {
      final alex = await adopt(tester, 'Alex');
      final dan = record('Dan');
      writeSelection(account: dan.accountKey);
      final result = RestoreResult(
        sessions: [alex],
        unavailable: [UnavailableAccount(dan, UnavailableReason.pendingAdopt)],
      );
      final before = selectionFile().readAsStringSync();

      await pump(tester, result);

      expect(
        text("Your last sign-in didn't finish. Sign in again."),
        findsOneWidget,
      );
      expect(button(openAlex), findsOneWidget);
      expect(button('Use a different address'), findsOneWidget);
      expect(find.bySemanticsLabel('Account, Alex'), findsNothing);
      expect(selectionFile().readAsStringSync(), before, reason: 'no tap yet');

      await tap(tester, button(openAlex));
      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      // The account screen shows before the selection write finishes: wait for the durable file.
      await settleOrFail(
        tester,
        done: () =>
            stored()['account'] == alex.record.accountKey &&
            stored()['pendingServer'] == null,
        what: 'the selected account to reach the selection file',
      );
      expect(stored(), {
        'account': alex.record.accountKey,
        'pendingServer': null,
      });

      await pump(tester, result);
      expect(
        find.bySemanticsLabel('Account, Alex'),
        findsOneWidget,
        reason: 'kept',
      );
    });

    testWidgets('a_failed_save_still_opens_the_account_with_its_own_code', (
      tester,
    ) async {
      final alex = await adopt(tester, 'Alex');
      final dan = record('Dan');
      writeSelection(account: dan.accountKey);
      final before = selectionFile().readAsStringSync();

      await pump(
        tester,
        RestoreResult(
          sessions: [alex],
          unavailable: [
            UnavailableAccount(dan, UnavailableReason.pendingAdopt),
          ],
        ),
        write: (file, contents) async => throw FileSystemException('SENTINEL'),
      );
      await tap(tester, button(openAlex));

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(logged, ['selection_write_failed']);
      expect(selectionFile().readAsStringSync(), before);
    });
  });

  group('a pending server and accounts already signed in on it', () {
    testWidgets('a_live_selected_account_still_wins_and_nothing_is_written', (
      tester,
    ) async {
      final alex = await adopt(tester, 'Alex');
      final bea = await adopt(tester, 'Bea', origin: _second);
      writeSelection(account: alex.record.accountKey, pending: _second);
      final before = selectionFile().readAsStringSync();

      await pump(tester, RestoreResult(sessions: [alex, bea]));

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(selectionFile().readAsStringSync(), before);
    });

    testWidgets('with_no_selection_it_lists_the_account_and_a_tap_selects_it', (
      tester,
    ) async {
      final alex = await adopt(tester, 'Alex');
      final bea = await adopt(tester, 'Bea', origin: _second);
      writeSelection(pending: _second);
      final before = selectionFile().readAsStringSync();
      final result = RestoreResult(sessions: [alex, bea]);

      await pump(tester, result);

      expect(
        text('Sign in to ${shownAddress(Uri.parse(_second))}'),
        findsOneWidget,
      );
      expect(button(openBea), findsOneWidget);
      expect(
        button(openAlex),
        findsNothing,
        reason: 'Alex is not on that server',
      );
      expect(
        selectionFile().readAsStringSync(),
        before,
        reason: 'nothing chosen',
      );

      await tap(tester, button(openBea));
      expect(find.bySemanticsLabel('Account, Bea'), findsOneWidget);
      // The account screen shows before the selection write finishes: wait for the durable file.
      await settleOrFail(
        tester,
        done: () =>
            stored()['account'] == bea.record.accountKey &&
            stored()['pendingServer'] == null,
        what: 'the selected account to reach the selection file',
      );
      expect(stored(), {
        'account': bea.record.accountKey,
        'pendingServer': null,
      });

      await pump(tester, result);
      expect(
        find.bySemanticsLabel('Account, Bea'),
        findsOneWidget,
        reason: 'persists',
      );
    });

    testWidgets('an_unavailable_selected_account_keeps_all_its_data', (
      tester,
    ) async {
      final bea = await adopt(tester, 'Bea', origin: _second);
      final dan = record('Dan');
      writeSelection(account: dan.accountKey, pending: _second);
      final data = accountData();

      await pump(
        tester,
        RestoreResult(
          sessions: [bea],
          unavailable: [
            UnavailableAccount(dan, UnavailableReason.keystoreUnavailable),
          ],
        ),
      );

      expect(
        text('Sign in to ${shownAddress(Uri.parse(_second))}'),
        findsOneWidget,
      );
      expect(button(openBea), findsOneWidget);
      expect(accountData(), data);
      expect(stored()['account'], dan.accountKey);
    });

    testWidgets('two_accounts_are_both_listed_and_none_is_chosen', (
      tester,
    ) async {
      final bea = await adopt(tester, 'Bea', origin: _second);
      final cy = await adopt(tester, 'Cy', origin: _second);
      final spelled = AccountSession(
        record: AccountRecord(
          server: Uri.parse('HTTPS://SECOND.example.org:443'),
          accountId: cy.record.accountId,
          name: 'Cy',
        ),
        server: cy.server,
        tokens: cy.tokens,
      );
      writeSelection(pending: _second);
      final before = selectionFile().readAsStringSync();

      await pump(tester, RestoreResult(sessions: [bea, spelled]));

      expect(button(openBea), findsOneWidget);
      expect(
        button('Open Cy (already signed in on $_shownSecond)'),
        findsOneWidget,
        reason: 'the spelling of the server does not matter',
      );
      expect(find.bySemanticsLabel('Account, Bea'), findsNothing);
      expect(selectionFile().readAsStringSync(), before);
    });
  });

  testWidgets('the_open_exits_fit_320dp_at_2x_text_with_48dp_targets', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    final bea = await adopt(tester, 'Bea', origin: _second);
    final cy = await adopt(tester, 'Cy', origin: _second);
    writeSelection(pending: _second);

    await pump(tester, RestoreResult(sessions: [bea, cy]));

    expect(tester.takeException(), isNull);
    for (final label in [
      openBea,
      'Open Cy (already signed in on $_shownSecond)',
    ]) {
      expect(tester.getSize(button(label)).height, greaterThanOrEqualTo(48));
    }
    expect(
      tester.getSize(button('Use a different address')).height,
      greaterThanOrEqualTo(48),
    );
  });
}
