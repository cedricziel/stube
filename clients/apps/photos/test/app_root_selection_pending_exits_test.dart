import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';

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
  Finder button(String label) => find.widgetWithText(TextButton, label);
  final dontFollow = "Don't follow $_second";

  /// Lets real I/O and what waits on it run for a while, as a person would wait.
  Future<void> elapse(WidgetTester tester) async {
    for (var i = 0; i < 12; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 25)),
      );
      await tester.pump(const Duration(milliseconds: 50));
    }
  }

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
      expect(text('Sign in to $_second'), findsOneWidget);
      expect(
        tester.getSize(button(dontFollow)).height,
        greaterThanOrEqualTo(48),
      );

      await tester.tap(button(dontFollow));
      await until(tester, 'Signed in as');
      expect(text('Signed in as Alex'), findsOneWidget);
      expect(stored(), {'account': null, 'pendingServer': null});

      await pump(tester, result);
      expect(text('Signed in as Alex'), findsOneWidget);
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
      expect(text('Sign in to $_second'), findsOneWidget);

      await tester.tap(button(dontFollow));
      await until(tester, "Your last sign-in didn't finish");
      expect(stored(), {'account': dan.accountKey, 'pendingServer': null});

      await pump(tester, result);
      expect(
        text("Your last sign-in didn't finish. Sign in again."),
        findsOneWidget,
      );
      expect(find.textContaining('Sign in to $_second'), findsNothing);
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

      expect(text('Sign in to $_second'), findsOneWidget);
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
      expect(text('Sign in to $_second'), findsOneWidget, reason: 'relaunch');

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
      expect(text('Signed in as Alex'), findsOneWidget, reason: 'stays gone');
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
        tester.getSemantics(find.widgetWithText(FilledButton, 'Sign in')).label,
        'Sign in to $_second',
      );
      expect(
        tester.getSemantics(button(dontFollow)).label,
        dontFollow,
        reason: 'what is said is what is shown',
      );
      semantics.dispose();
    });
  });
}
