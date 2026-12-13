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
  Finder tryAgain() => find.widgetWithText(FilledButton, 'Try again');
  final openAlex = 'Open Alex on $home';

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

  group('an explicit choice and a start that is still running', () {
    final dan = record('Dan');
    RestoreResult locked(AccountSession alex) => RestoreResult(
      sessions: [alex],
      unavailable: [UnavailableAccount(dan, UnavailableReason.accountLocked)],
    );

    testWidgets('open_before_a_retry_finishes_keeps_that_account', (
      tester,
    ) async {
      final alex = await adopt(tester, 'Alex');
      writeSelection(account: dan.accountKey);
      await pump(tester, locked(alex));
      expect(
        text('Another task is using your account. Try again in a moment.'),
        findsOneWidget,
      );

      scripted.gate = Completer<void>();
      await tester.tap(tryAgain());
      await tester.tap(button(openAlex));
      await until(tester, 'Signed in as Alex');
      expect(stored()['account'], alex.record.accountKey);

      scripted.gate!.complete();
      await elapse(tester);

      expect(scripted.restores, 2, reason: 'the retry did run');
      expect(text('Signed in as Alex'), findsOneWidget);
      expect(find.textContaining('Another task'), findsNothing);
      expect(stored()['account'], alex.record.accountKey);
    });

    testWidgets('a_late_restore_cannot_undo_an_open_whose_save_failed', (
      tester,
    ) async {
      final alex = await adopt(tester, 'Alex');
      writeSelection(account: dan.accountKey);
      await pump(
        tester,
        locked(alex),
        write: (file, contents) async => throw FileSystemException('SENTINEL'),
      );

      scripted.gate = Completer<void>();
      await tester.tap(tryAgain());
      await tester.tap(button(openAlex));
      await until(tester, 'Signed in as Alex');
      scripted.gate!.complete();
      await elapse(tester);

      expect(text('Signed in as Alex'), findsOneWidget);
      expect(find.textContaining('Another task'), findsNothing);
      expect(stored()['account'], dan.accountKey, reason: 'the save failed');
    });

    testWidgets('a_late_restore_after_open_still_shows_that_account', (
      tester,
    ) async {
      final alex = await adopt(tester, 'Alex');
      writeSelection(account: dan.accountKey);
      await pump(tester, locked(alex));

      scripted.gate = Completer<void>();
      await tester.tap(button(openAlex));
      await tester.tap(tryAgain());
      await until(tester, 'Signed in as Alex');

      scripted.gate!.complete();
      await elapse(tester);

      expect(text('Signed in as Alex'), findsOneWidget);
      expect(stored()['account'], alex.record.accountKey);
    });
  });
}
