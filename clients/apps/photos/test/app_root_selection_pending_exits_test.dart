import 'dart:async';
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
const _third = 'https://third.example.org';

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

http.Client _servers(Iterable<String> origins) => MockClient((request) async {
  final origin = request.url.origin;
  if (!origins.contains(origin)) {
    return http.Response('', 404);
  }
  Map<String, Object?> body;
  switch (request.url.path) {
    case '/.well-known/stube':
      body = {
        'name': 'Server',
        'version': '0.1.0',
        'modules': const <Object?>[],
        'links': {
          'openid-configuration': '$origin/.well-known/openid-configuration',
        },
      };
    case '/.well-known/openid-configuration':
      body = {
        'issuer': origin,
        'authorization_endpoint': '$origin/oauth/authorize',
        'token_endpoint': '$origin/oauth/token',
        'jwks_uri': '$origin/.well-known/jwks.json',
      };
    default:
      return http.Response('', 404);
  }
  return http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );
});

final _shownSecond = _second.replaceFirst('https://', '');
final _shownThird = _third.replaceFirst('https://', '');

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

  Future<AccountSession> adopt(WidgetTester tester, String name) async {
    await real(tester, () => phone.seed(signIn: false));
    final result = await real(
      tester,
      () => phone.sessions().adopt(
        serverAt(home),
        signedIn(
          account: 'stube:identity:account:${name.toLowerCase()}',
          name: name,
          sid: 'sid-${name.toLowerCase()}',
        ),
      ),
    );
    return (result as SessionAdopted).session;
  }

  AccountRecord record(String name) => AccountRecord(
    server: Uri.parse(home),
    accountId: 'stube:identity:account:${name.toLowerCase()}',
    name: name,
  );

  /// Starts the app over [result]; a relaunch is another call.
  Future<void> pump(
    WidgetTester tester,
    RestoreResult result, {
    Future<void> Function(File, String)? write,
    http.Client? network,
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
        httpClient: network ?? silentNetwork(),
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
  // An address too wide for its line is read out whole.
  Finder button(String label) => find.ancestor(
    of: find.byWidgetPredicate(
      (widget) =>
          widget is Text && (widget.semanticsLabel ?? widget.data) == label,
    ),
    matching: find.byType(TextButton),
  );
  final dontFollow = "Don't follow ${shownAddress(Uri.parse(_second))}";

  Future<void> until(WidgetTester tester, String shown) => settle(
    tester,
    done: () => find.textContaining(shown).evaluate().isNotEmpty,
  );

  group("a pending server's exits", () {
    testWidgets('dont_follow_clears_it_and_it_stays_gone_after_a_relaunch', (
      tester,
    ) async {
      final alex = await adopt(tester, 'Alex');
      writeSelection(pending: _second);
      final result = RestoreResult(sessions: [alex]);

      await pump(tester, result);
      expect(
        text('Sign in to ${shownAddress(Uri.parse(_second))}'),
        findsOneWidget,
      );
      expect(
        tester.getSize(button(dontFollow)).height,
        greaterThanOrEqualTo(48),
      );

      await tester.tap(button(dontFollow));
      await settle(
        tester,
        done: () => find.byTooltip('Account').evaluate().isNotEmpty,
      );
      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(stored(), {'account': null, 'pendingServer': null});

      await pump(tester, result);
      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(find.textContaining('Sign in to'), findsNothing);
    });

    testWidgets('dont_follow_leaves_the_selected_account_as_it_was', (
      tester,
    ) async {
      final dan = record('Dan');
      writeSelection(account: dan.accountKey, pending: _second);
      final result = RestoreResult(
        unavailable: [UnavailableAccount(dan, UnavailableReason.pendingAdopt)],
      );

      await pump(tester, result);
      expect(
        text('Sign in to ${shownAddress(Uri.parse(_second))}'),
        findsOneWidget,
      );

      await tester.tap(button(dontFollow));
      await until(tester, "Your last sign-in didn't finish");
      expect(stored(), {'account': dan.accountKey, 'pendingServer': null});

      await pump(tester, result);
      expect(
        text("Your last sign-in didn't finish. Sign in again."),
        findsOneWidget,
      );
      expect(
        find.textContaining('Sign in to ${shownAddress(Uri.parse(_second))}'),
        findsNothing,
      );
    });

    testWidgets('a_failed_save_keeps_the_step_and_says_so', (tester) async {
      final alex = await adopt(tester, 'Alex');
      writeSelection(pending: _second);
      final before = selectionFile().readAsStringSync();

      await pump(
        tester,
        RestoreResult(sessions: [alex]),
        write: (file, contents) async => throw FileSystemException('SENTINEL'),
      );
      await tester.tap(button(dontFollow));
      await until(tester, "Couldn't save your choice");

      expect(
        text('Sign in to ${shownAddress(Uri.parse(_second))}'),
        findsOneWidget,
      );
      expect(
        text("Couldn't save your choice on this phone. Try again."),
        findsOneWidget,
      );
      expect(selectionFile().readAsStringSync(), before);
      expect(logged, ['selection_write_failed']);
    });

    testWidgets('a_different_address_keeps_it_until_another_server_is_saved', (
      tester,
    ) async {
      final alex = await adopt(tester, 'Alex');
      writeSelection(pending: _second);
      final result = RestoreResult(sessions: [alex]);
      final network = _servers([_second, _third]);

      await pump(tester, result, network: network);
      await tester.tap(button('Use a different address'));
      await settle(
        tester,
        done: () => find.text('Find your Stube').evaluate().isNotEmpty,
      );
      expect(text('Find your Stube'), findsOneWidget);
      expect(stored()['pendingServer'], _second, reason: 'leaving is not it');

      await pump(tester, result, network: network);
      expect(
        text('Sign in to ${shownAddress(Uri.parse(_second))}'),
        findsOneWidget,
        reason: 'relaunch',
      );

      await tester.tap(button('Use a different address'));
      await settle(
        tester,
        done: () => find.text('Find your Stube').evaluate().isNotEmpty,
      );
      await tester.enterText(find.byType(TextField), _third);
      await tester.pump();
      await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
      await until(tester, 'Connected to');
      await settle(tester, done: () => stored()['pendingServer'] == null);
      expect(stored(), {'account': null, 'pendingServer': null});

      await pump(tester, result, network: network);
      expect(
        find.bySemanticsLabel('Account, Alex'),
        findsOneWidget,
        reason: 'stays gone',
      );
    });

    testWidgets('saving_the_pending_server_itself_keeps_it', (tester) async {
      final alex = await adopt(tester, 'Alex');
      writeSelection(pending: _second);

      await pump(
        tester,
        RestoreResult(sessions: [alex]),
        network: _servers([_second]),
      );
      await tester.tap(button('Use a different address'));
      await settle(
        tester,
        done: () => find.text('Find your Stube').evaluate().isNotEmpty,
      );
      await tester.enterText(find.byType(TextField), _second);
      await tester.pump();
      await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
      await until(tester, 'Connected to');
      await elapse(tester);

      expect(stored()['pendingServer'], _second);
    });

    for (final fail in [false, true]) {
      testWidgets('another_address_waits_while_dont_follow_saves_fail_$fail', (
        tester,
      ) async {
        final alex = await adopt(tester, 'Alex');
        writeSelection(pending: _second);
        final gate = Completer<void>();

        await pump(
          tester,
          RestoreResult(sessions: [alex]),
          write: (file, contents) async {
            await gate.future;
            if (fail) {
              throw FileSystemException('SENTINEL');
            }
            await writeSelectionFile(file, contents);
          },
        );
        await tester.tap(button(dontFollow));
        await tester.tap(button('Use a different address'));
        await tester.pump();

        expect(
          tester
              .widget<TextButton>(button('Use a different address'))
              .onPressed,
          isNull,
          reason: 'disabled while it saves',
        );
        expect(tester.widget<TextButton>(button(dontFollow)).onPressed, isNull);
        expect(text('Find your Stube'), findsNothing);

        gate.complete();
        if (fail) {
          await settle(
            tester,
            done: () =>
                tester
                    .widget<TextButton>(button('Use a different address'))
                    .onPressed !=
                null,
          );
        } else {
          await settle(
            tester,
            done: () =>
                find.bySemanticsLabel('Account, Alex').evaluate().isNotEmpty,
          );
        }

        expect(text('Find your Stube'), findsNothing);
        if (fail) {
          expect(
            text('Sign in to ${shownAddress(Uri.parse(_second))}'),
            findsOneWidget,
          );
          expect(
            tester
                .widget<TextButton>(button('Use a different address'))
                .onPressed,
            isNotNull,
            reason: 'back again',
          );
        } else {
          expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
        }
      });
    }

    testWidgets('a_failed_clear_says_so_and_a_relaunch_offers_the_exits', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      final alex = await adopt(tester, 'Alex');
      writeSelection(pending: _second);
      final before = selectionFile().readAsStringSync();
      final result = RestoreResult(sessions: [alex]);
      final network = _servers([_second, _third]);

      await pump(
        tester,
        result,
        network: network,
        write: (file, contents) async => throw FileSystemException('SENTINEL'),
      );
      await tester.tap(button('Use a different address'));
      await settle(
        tester,
        done: () => find.text('Find your Stube').evaluate().isNotEmpty,
      );
      await tester.enterText(find.byType(TextField), _third);
      await tester.pump();
      await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
      await until(tester, 'Connected to');

      expect(
        text(
          "Added $_shownThird. This phone couldn't forget that you were moving to $_shownSecond.",
        ),
        findsOneWidget,
      );
      expectLiveNotice(
        tester,
        "Added $_shownThird. This phone couldn't forget that you were moving to $_shownSecond.",
      );
      semantics.dispose();
      expect(selectionFile().readAsStringSync(), before);

      await pump(tester, result, network: network);
      expect(
        text('Sign in to ${shownAddress(Uri.parse(_second))}'),
        findsOneWidget,
      );
      expect(button(dontFollow), findsOneWidget);
    });

    testWidgets('two_saves_in_a_row_the_last_one_wins_and_logs_once', (
      tester,
    ) async {
      final alex = await adopt(tester, 'Alex');
      writeSelection(pending: _second);
      var writes = 0;
      const fourth = 'https://fourth.example.org';

      await pump(
        tester,
        RestoreResult(sessions: [alex]),
        network: _servers([_second, _third, fourth]),
        write: (file, contents) async {
          if (writes++ == 0) {
            throw FileSystemException('SENTINEL');
          }
          await writeSelectionFile(file, contents);
        },
      );
      for (final address in [_third, fourth]) {
        await tester.tap(button('Use a different address'));
        await settle(
          tester,
          done: () => find.text('Find your Stube').evaluate().isNotEmpty,
        );
        await tester.enterText(find.byType(TextField), address);
        await tester.pump();
        await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
        await until(tester, 'Connected to $address');
        await elapse(tester);
      }

      expect(stored(), {'account': null, 'pendingServer': null});
      expect(logged, ['selection_write_failed'], reason: 'once, no values');
      expect(find.textContaining("couldn't forget"), findsNothing);
    });

    testWidgets('the_step_reads_and_fits_at_320dp_and_2x_text', (tester) async {
      final semantics = tester.ensureSemantics();
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.view.reset);
      addTearDown(tester.platformDispatcher.clearAllTestValues);
      final alex = await adopt(tester, 'Alex');
      writeSelection(pending: _second);

      await pump(tester, RestoreResult(sessions: [alex]));

      expect(tester.takeException(), isNull);
      for (final label in [dontFollow, 'Use a different address']) {
        expect(tester.getSize(button(label)).height, greaterThanOrEqualTo(48));
      }
      expect(
        tester.getSemantics(button(dontFollow)).label,
        dontFollow,
        reason: 'what is said is what is shown',
      );
      semantics.dispose();
    });
  });
}
