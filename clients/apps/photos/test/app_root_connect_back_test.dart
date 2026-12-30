import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';

import 'support/app_fixture.dart';

const _second = 'https://second.example.org';

/// Sessions whose restore answers what the test scripts, and waits for [gate] when it is set.
class _Scripted extends AccountSessions {
  _Scripted(this.result, Directory base, SecretStore secrets)
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
      );

  final RestoreResult result;
  Completer<void>? gate;
  var restores = 0;

  @override
  Future<RestoreResult> restore(List<Server> servers) async {
    restores++;
    await gate?.future;
    return result;
  }
}

final shownHome = home.replaceFirst('https://', '');

void main() {
  late Phone phone;
  late List<String> logged;
  late _Scripted scripted;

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
        createSessions: (base) =>
            scripted = _Scripted(result, base, phone.secrets),
      ),
    );
    await settle(tester);
  }

  Finder text(String value) => find.text(value);
  Finder button(String label) => find.widgetWithText(TextButton, label);

  final dan = record('Dan');
  RestoreResult signedOut(AccountSession alex) =>
      RestoreResult(sessions: [alex], signedOut: [dan]);

  testWidgets('the_address_page_has_a_visible_back_that_asks_nothing', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final alex = await adopt(tester, 'Alex');
    writeSelection(account: dan.accountKey);
    final before = selectionFile().readAsStringSync();
    await pump(tester, signedOut(alex));
    final restores = scripted.restores;

    await tester.tap(button('Use a different address'));
    await tester.pump();

    final back = find.byTooltip('Back');
    expect(back, findsOneWidget);
    expect(tester.getSize(back).height, greaterThanOrEqualTo(48));
    expect(tester.getSize(back).width, greaterThanOrEqualTo(48));
    expect(tester.getSemantics(back).label, 'Back');

    await tester.tap(back);
    await elapse(tester);

    expect(text('You were signed out. Sign in again.'), findsOneWidget);
    expect(button('Open Alex on $shownHome'), findsOneWidget);
    expect(scripted.restores, restores, reason: 'no restore on the way back');
    expect(selectionFile().readAsStringSync(), before);
    semantics.dispose();
  });

  testWidgets('what_was_typed_is_still_there_when_the_person_comes_back', (
    tester,
  ) async {
    final alex = await adopt(tester, 'Alex');
    writeSelection(account: dan.accountKey);
    await pump(tester, signedOut(alex));

    await tester.tap(button('Use a different address'));
    await tester.pump();
    await tester.enterText(find.byType(TextField), 'https://typed.example');
    await tester.pump();
    await tester.tap(find.byTooltip('Back'));
    await elapse(tester);
    await tester.tap(button('Use a different address'));
    await tester.pump();

    expect(
      tester.widget<TextField>(find.byType(TextField)).controller!.text,
      'https://typed.example',
    );
  });

  testWidgets('a_page_without_a_page_to_go_back_to_has_no_back', (
    tester,
  ) async {
    final gone = AccountRecord(
      server: Uri.parse('https://gone.example'),
      accountId: 'stube:identity:account:gone',
      name: 'Gone',
    );
    await adopt(tester, 'Alex');
    await pump(tester, RestoreResult(signedOut: [gone]));

    expect(find.text('Find your Stube'), findsOneWidget);
    expect(find.byTooltip('Back'), findsNothing);
  });
}
