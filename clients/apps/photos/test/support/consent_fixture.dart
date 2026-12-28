import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'app_fixture.dart';
import 'identity_fixture.dart';

const danSubject = 'stube:identity:account:dan';
const carlSubject = 'stube:identity:account:carl';

/// Sessions that record every call to adopt, and keep the sign-in only once [gate] opens.
class SpySessions extends AccountSessions {
  SpySessions(Directory base, SecretStore secrets)
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
      );

  /// The server and account of each call, in order.
  final adopted = <String>[];

  /// Refuses the sign-in for this reason instead of keeping it, when set.
  AdoptFailure? refuse;

  /// How many calls have returned, kept or refused.
  int returned = 0;

  /// Holds the call until it completes, as a slow keystore does.
  Completer<void>? gate;

  @override
  Future<AdoptResult> adopt(
    Server server,
    SignInSucceeded result, {
    bool Function()? isCurrent,
    FutureOr<void> Function()? onCommitAccepted,
  }) async {
    adopted.add('${canonicalOrigin(server.origin)} ${result.account.subject}');
    await gate?.future;
    if (isCurrent?.call() == false) {
      returned++;
      return const AdoptFailed(AdoptFailure.abandoned);
    }
    final failure = refuse;
    if (failure != null) {
      returned++;
      return AdoptFailed(failure);
    }
    final kept = await super.adopt(
      server,
      result,
      isCurrent: isCurrent,
      onCommitAccepted: onCommitAccepted,
    );
    returned++;
    return kept;
  }
}

/// A phone with Dan signed in and the person following the server he signed in to, and the app
/// over it. One place for what the consent tests share.
class Consent {
  Consent(this.key);

  final JsonWebKey key;
  late Phone phone;
  late FakeBrowser browser;
  late FakeServer server;
  late SpySessions sessions;
  final logged = <String>[];

  late final alexKey = accountKeyFor(Uri.parse(home), subject);
  late final danKey = accountKeyFor(Uri.parse(home), danSubject);
  late final carlKey = accountKeyFor(Uri.parse(home), carlSubject);

  Future<void> setUp() async {
    phone = await Phone.create();
    browser = FakeBrowser()..answer = FakeBrowser.approveOwn;
    server = FakeServer(key)..browser = browser;
  }

  Future<void> tearDown() => phone.dispose();

  File get selectionFile => File('${phone.accounts.path}/selection.json');
  Map<String, Object?> get selection =>
      jsonDecode(selectionFile.readAsStringSync()) as Map<String, Object?>;

  void select({String? account, String? pending}) =>
      selectionFile.writeAsStringSync(
        jsonEncode({'account': account, 'pendingServer': pending}),
      );

  /// What is kept about accounts: the accounts file and every secret.
  Map<String, String> kept() => {
    'accounts.json': phone.accountsFile.readAsStringSync(),
    for (final e in phone.secrets.values.entries) e.key: e.value,
  };

  /// Dan is signed in, and the person chose to follow [home], which has no sign-in of its own.
  Future<void> followHomeWithDan(WidgetTester tester) async {
    await real(
      tester,
      () => phone.seed(
        account: signedIn(
          account: danSubject,
          name: 'Dan',
          sid: 'sid-dan',
          refresh: 'refresh-dan',
        ),
      ),
    );
    select(pending: home);
  }

  Future<void> pumpApp(
    WidgetTester tester, {
    Future<void> Function(File, String)? write,
  }) async {
    await tester.pumpWidget(
      StubeApp(
        httpClient: server.client,
        openStorage: phone.open,
        secrets: phone.secrets,
        browser: browser,
        lockTimeout: const Duration(milliseconds: 500),
        selectionLog: logged.add,
        selectionWrite: write,
        createSessions: (base) => sessions = SpySessions(base, phone.secrets),
      ),
    );
    await started(tester);
  }

  /// Waits for the start to finish, which takes longer with more accounts to restore.
  Future<void> started(WidgetTester tester) async {
    for (var i = 0; i < 4; i++) {
      await settle(tester);
      if (find.byType(StubeLoading).evaluate().isEmpty) {
        return;
      }
    }
  }

  /// Builds the app again over the same state, as a parent that rebuilds does.
  Future<void> rebuild(WidgetTester tester) async {
    await tester.pumpWidget(
      StubeApp(
        httpClient: server.client,
        openStorage: phone.open,
        secrets: phone.secrets,
        browser: browser,
        lockTimeout: const Duration(milliseconds: 500),
        selectionLog: logged.add,
        createSessions: (base) => sessions,
      ),
    );
    await tester.pump();
  }

  /// Closes the app, as the person swiping it away does.
  Future<void> close(WidgetTester tester) async {
    await tester.pumpWidget(const SizedBox());
    await tester.pump();
  }

  Finder text(String value) => value.startsWith('Signed in as ')
      ? find.bySemanticsLabel(
          'Account, ${value.substring('Signed in as '.length)}',
        )
      : value.startsWith('Account, ')
      ? find.bySemanticsLabel(value)
      : find.text(value);
  // "Sign in with browser" right after connecting, "Sign in" for a saved server.
  Finder signIn() => find.ancestor(
    of: find.textContaining(RegExp(r'^Sign in( with browser)?$')),
    matching: find.byType(FilledButton),
  );
  Finder textButton(String label) => find.widgetWithText(TextButton, label);
  Finder textContaining(String value) => value == 'Signed in as'
      ? find.byTooltip('Account')
      : find.textContaining(value);
  Finder openDan() => find.textContaining('Open Dan');

  bool signInEnabled(WidgetTester tester) =>
      tester.widget<FilledButton>(signIn()).onPressed != null;

  /// Opens the browser sign-in and leaves the browser open until the returned gate completes.
  Future<Completer<void>> startFlow(WidgetTester tester) async {
    final gate = Completer<void>();
    browser.gate = gate;
    await tester.tap(signIn());
    await tester.pump();
    return gate;
  }

  /// Starts a sign-in whose keeping is held open, and returns the gate that lets it finish.
  Future<Completer<void>> keeping(WidgetTester tester) async {
    sessions.gate = Completer<void>();
    await tester.tap(signIn());
    await settle(tester, done: () => sessions.adopted.isNotEmpty);
    return sessions.gate!;
  }

  /// Lets whatever the browser's late answer starts run to its end.
  Future<void> finish(WidgetTester tester, Completer<void> gate) async {
    gate.complete();
    await elapse(tester);
    await elapse(tester);
  }

  /// From the sign-in step to the address screen, a server typed and connected.
  Future<void> connectHome(WidgetTester tester) async {
    await tester.tap(textButton('Use a different address'));
    await tester.pump();
    await tester.enterText(find.byType(TextField), 'home.example.org');
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
    await settle(tester, done: () => text('Found').evaluate().isNotEmpty);
  }

  /// No code, state, verifier, token, session or address of the sign-in is in a log or on screen.
  void expectPrivate(WidgetTester tester) {
    final secrets = <String>[
      for (final request in browser.opened) ...[
        request.queryParameters['state']!,
        request.queryParameters['code_challenge']!,
        'for-${request.queryParameters['nonce']}',
      ],
      'code-1',
      refreshToken,
      accessToken,
      'session-1',
      'sid-dan',
      'refresh-dan',
    ];
    final shown = tester
        .widgetList<Text>(find.byType(Text))
        .map((t) => t.data ?? '')
        .join('\n');
    for (final secret in secrets) {
      expect(logged.join('\n'), isNot(contains(secret)));
      expect(shown, isNot(contains(secret)));
    }
    expect(logged.join('\n'), isNot(contains('http')));
    expect(logged.join('\n'), isNot(contains('?')));
    expect(logged.toSet(), everyElement(isIn(_codes)));
  }

  static const _codes = {'sign_in_abandoned', 'selection_write_failed'};
}
