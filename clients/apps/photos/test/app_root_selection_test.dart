import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart' show shownAddress;

import 'support/app_fixture.dart';

const _second = 'https://second.example.org';
const _oldSubject = subject;
const _newSubject = 'stube:identity:account:bea';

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

String _keyOf(String account, [String origin = home]) =>
    accountKeyFor(Uri.parse(origin), account);

AccountRecord _record(String account, [String origin = home]) =>
    AccountRecord(server: Uri.parse(origin), accountId: account);

void main() {
  late Phone phone;
  late List<String> logged;
  late List<Uri> asked;

  setUp(() async {
    phone = await Phone.create();
    logged = [];
    asked = [];
  });
  tearDown(() => phone.dispose());

  File selectionFile() => File('${phone.accounts.path}/selection.json');

  void writeSelection({String? account, String? pending}) {
    phone.accounts.createSync(recursive: true);
    selectionFile().writeAsStringSync(
      jsonEncode({'account': account, 'pendingServer': pending}),
    );
  }

  /// What is on the phone besides the selection file: records, folders, secrets' files.
  Map<String, String> accountData() => {
    for (final e in phone.files().entries)
      if (!e.key.endsWith('selection.json') && !e.key.endsWith('.tmp'))
        e.key: e.value,
  };

  /// Two signed-in accounts on [home]: the old one first, then Bea.
  Future<List<AccountSession>> twoAccounts(WidgetTester tester) async {
    final old = await real(tester, () => phone.seed());
    final bea = await real(
      tester,
      () => phone.sessions().adopt(
        serverAt(home),
        signedIn(account: _newSubject, name: 'Bea', sid: 'session-2'),
      ),
    );
    return [old!, (bea as SessionAdopted).session];
  }

  Future<void> pump(
    WidgetTester tester,
    RestoreResult result, {
    List<Server>? servers,
    String? rawServers,
  }) async {
    await real(
      tester,
      () => phone.seed(servers: servers ?? [serverAt(home)], signIn: false),
    );
    if (rawServers != null) {
      File('${phone.root.path}/servers.json').writeAsStringSync(rawServers);
    }
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(
      StubeApp(
        httpClient: MockClient((request) async {
          asked.add(request.url);
          return http.Response('', 404);
        }),
        openStorage: phone.open,
        secrets: phone.secrets,
        lockTimeout: const Duration(milliseconds: 200),
        selectionLog: logged.add,
        createSessions: (base) => _Scripted(result, base, phone.secrets),
      ),
    );
    await settle(tester);
  }

  Finder text(String value) => find.text(value);

  group('the selected account wins', () {
    testWidgets('a_stored_choice_of_a_lost_server_is_not_a_first_launch', (
      tester,
    ) async {
      writeSelection(pending: _second);

      await pump(tester, const RestoreResult(), servers: []);

      expect(find.text('Find your Stube'), findsOneWidget);
      expect(find.text('Connect to your Stube'), findsNothing);
    });

    testWidgets(
      'a_selected_account_beats_an_older_live_one_and_stays_after_a_restart',
      (tester) async {
        final sessions = await twoAccounts(tester);
        writeSelection(account: sessions[1].record.accountKey);
        final before = accountData();
        final result = RestoreResult(sessions: sessions);

        await pump(tester, result);
        expect(find.bySemanticsLabel('Account, Bea'), findsOneWidget);

        await pump(tester, result);
        expect(find.bySemanticsLabel('Account, Bea'), findsOneWidget);
        expect(accountData(), before, reason: 'no account data changed');
      },
    );

    testWidgets('with_no_selection_the_oldest_live_account_still_wins', (
      tester,
    ) async {
      final sessions = await twoAccounts(tester);

      await pump(tester, RestoreResult(sessions: sessions));

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(selectionFile().existsSync(), isFalse);
    });

    testWidgets(
      'a_selected_account_that_needs_sign_in_again_beats_an_old_live_one',
      (tester) async {
        final sessions = await twoAccounts(tester);
        writeSelection(account: _keyOf(_newSubject));
        final before = accountData();

        await pump(
          tester,
          RestoreResult(
            sessions: [sessions[0]],
            signedOut: [_record(_newSubject)],
          ),
        );

        expect(
          text('Sign in to ${shownAddress(Uri.parse(home))}'),
          findsOneWidget,
        );
        expect(text('You were signed out. Sign in again.'), findsOneWidget);
        expect(find.bySemanticsLabel('Account, Alex'), findsNothing);
        expect(accountData(), before);
      },
    );

    testWidgets('a_selected_unavailable_account_beats_an_old_live_one', (
      tester,
    ) async {
      final sessions = await twoAccounts(tester);
      writeSelection(account: _keyOf(_newSubject));

      await pump(
        tester,
        RestoreResult(
          sessions: [sessions[0]],
          unavailable: [
            UnavailableAccount(
              _record(_newSubject),
              UnavailableReason.pendingAdopt,
            ),
          ],
        ),
      );

      expect(
        text("Your last sign-in didn't finish. Sign in again."),
        findsOneWidget,
      );
      expect(find.bySemanticsLabel('Account, Alex'), findsNothing);
    });
  });

  group('a server the person chose to follow', () {
    testWidgets(
      'beats_a_selected_account_that_is_not_live_and_after_a_restart',
      (tester) async {
        writeSelection(account: _keyOf(_oldSubject), pending: _second);
        final result = RestoreResult(
          unavailable: [
            UnavailableAccount(
              _record(_oldSubject),
              UnavailableReason.keystoreUnavailable,
            ),
          ],
        );
        final servers = [serverAt(home), serverAt(_second)];
        await real(tester, () => phone.seed(servers: servers, signIn: false));
        final before = selectionFile().readAsStringSync();

        await pump(tester, result, servers: servers);
        expect(
          text('Sign in to ${shownAddress(Uri.parse(_second))}'),
          findsOneWidget,
        );

        await pump(tester, result, servers: servers);
        expect(
          text('Sign in to ${shownAddress(Uri.parse(_second))}'),
          findsOneWidget,
        );
        expect(selectionFile().readAsStringSync(), before);
      },
    );

    testWidgets('loses_to_a_selected_account_that_is_live', (tester) async {
      final sessions = await twoAccounts(tester);
      writeSelection(account: sessions[0].record.accountKey, pending: _second);
      final servers = [serverAt(home), serverAt(_second)];
      await real(
        tester,
        () async =>
            FileServerStorage(File('${phone.root.path}/servers.json'))
                .save(servers),
      );
      final result = RestoreResult(sessions: sessions);

      await pump(tester, result, servers: servers);
      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);

      await pump(tester, result, servers: servers);
      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(
        jsonDecode(selectionFile().readAsStringSync()),
        containsPair('pendingServer', _second),
        reason: 'the explicit choice that still works leaves the pending one',
      );
    });

    testWidgets('missing_from_the_saved_servers_is_ignored_this_run_and_kept', (
      tester,
    ) async {
      final sessions = await twoAccounts(tester);
      writeSelection(
        account: sessions[0].record.accountKey,
        pending: 'https://gone.example.org',
      );
      final before = selectionFile().readAsStringSync();

      await pump(tester, RestoreResult(sessions: [sessions[0]]));

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(selectionFile().readAsStringSync(), before, reason: 'not dropped');
      expect(logged, ['selection_pending_unknown']);
    });

    for (final broken in <String, String>{
      'an_unreadable_server_list': '{not json',
      'an_empty_server_list': '[]',
    }.entries) {
      testWidgets(
        '${broken.key}_ignores_a_pending_server_without_dropping_or_asking_it',
        (tester) async {
          final sessions = await twoAccounts(tester);
          writeSelection(
            account: sessions[1].record.accountKey,
            pending: _second,
          );
          final before = selectionFile().readAsStringSync();
          final result = RestoreResult(sessions: sessions);

          await pump(tester, result, rawServers: broken.value);
          expect(
            find.bySemanticsLabel('Account, Bea'),
            findsOneWidget,
            reason: 'live selected wins',
          );

          writeSelection(pending: _second);
          final unselected = selectionFile().readAsStringSync();
          await pump(tester, result, rawServers: broken.value);
          expect(
            find.bySemanticsLabel('Account, Alex'),
            findsOneWidget,
            reason: 'tiers, not the pending step',
          );
          expect(
            text('Sign in to ${shownAddress(Uri.parse(_second))}'),
            findsNothing,
          );

          expect(selectionFile().readAsStringSync(), unselected);
          expect(before, isNot(unselected));
          expect(asked.where((u) => u.origin == _second), isEmpty);
          expect(logged, [
            'selection_pending_unknown',
            'selection_pending_unknown',
          ], reason: 'once in each of the two runs');
        },
      );
    }

    testWidgets(
      'missing_from_the_saved_servers_falls_through_to_the_selected_page',
      (tester) async {
        writeSelection(
          account: _keyOf(_oldSubject),
          pending: 'https://gone.example.org',
        );
        await real(tester, () => phone.seed(signIn: false));

        await pump(tester, RestoreResult(signedOut: [_record(_oldSubject)]));

        expect(text('You were signed out. Sign in again.'), findsOneWidget);
        expect(
          text('Sign in to ${shownAddress(Uri.parse(home))}'),
          findsOneWidget,
        );
      },
    );

    for (final storage in [RestoreStorage.busy, RestoreStorage.unreadable]) {
      testWidgets(
        '${storage.name}_storage_keeps_its_retry_page_and_reads_no_selection',
        (tester) async {
          writeSelection(
            account: 'not-an-account',
            pending: 'https://gone.example.org',
          );
          final before = selectionFile().readAsStringSync();

          await pump(tester, RestoreResult(storage: storage));

          expect(
            text(
              storage == RestoreStorage.busy
                  ? 'Another task is using your saved accounts. Try again in a moment.'
                  : "Couldn't read your saved accounts from this phone. Try again.",
            ),
            findsOneWidget,
          );
          expect(
            logged,
            isEmpty,
            reason: 'nothing is evaluated against an incomplete result',
          );
          expect(selectionFile().readAsStringSync(), before);
        },
      );
    }
  });

  group('what cannot be used falls back to the default order', () {
    testWidgets('an_unknown_account_key_is_ignored_and_logged', (tester) async {
      final sessions = await twoAccounts(tester);
      writeSelection(account: 'not-an-account');

      await pump(tester, RestoreResult(sessions: sessions));

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(logged, ['selection_account_unknown']);
    });

    testWidgets('an_unreadable_file_falls_back_and_stays_untouched', (
      tester,
    ) async {
      final sessions = await twoAccounts(tester);
      selectionFile().writeAsStringSync('{"account": ');

      await pump(tester, RestoreResult(sessions: sessions));

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(selectionFile().readAsStringSync(), '{"account": ');
      expect(logged, ['selection_invalid']);
    });

    testWidgets('a_refused_grant_never_reads_or_writes_the_selection', (
      tester,
    ) async {
      await real(tester, () => phone.seed());
      selectionFile().writeAsStringSync('{"account": ');
      final before = phone.files();
      platform(TargetPlatform.linux);

      await tester.pumpWidget(
        StubeApp(
          httpClient: silentNetwork(),
          openStorage: phone.open,
          secrets: phone.secrets,
          selectionLog: logged.add,
        ),
      );
      await settle(tester);

      expect(
        text(
          "Can't keep your account private on this phone right now. Try again.",
        ),
        findsOneWidget,
      );
      expect(
        logged,
        isEmpty,
        reason: 'an unreadable file would have been logged',
      );
      expect(phone.files(), before);
    });
  });

  testWidgets('the_selection_file_does_not_disturb_the_real_restore', (
    tester,
  ) async {
    await real(tester, () => phone.seed());
    await real(
      tester,
      () => AccountSelection(selectionFile()).select(_keyOf(_oldSubject)),
    );

    await tester.pumpWidget(
      StubeApp(
        httpClient: silentNetwork(),
        openStorage: phone.open,
        secrets: phone.secrets,
        lockTimeout: const Duration(milliseconds: 200),
        selectionLog: logged.add,
      ),
    );
    await settle(tester);

    expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    expect(logged, isEmpty);
  });
}
