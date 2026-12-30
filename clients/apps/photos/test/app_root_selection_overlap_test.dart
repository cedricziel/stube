import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/main.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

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
  final openAlex = 'Open Alex on $shownHome';
  const quiet =
      "Signed in. This phone couldn't save which account to open next time.";

  /// A save that fails after [gate] opens, or writes for real when [fail] is false.
  Future<void> Function(File, String) save(Completer<void> gate, bool fail) =>
      (file, contents) async {
        await gate.future;
        if (fail) {
          throw FileSystemException('SENTINEL');
        }
        await writeSelectionFile(file, contents);
      };

  /// Frame by frame for a while, as a person watches: nothing but [alright] may ever be shown.
  Future<void> watch(
    WidgetTester tester, {
    required bool Function() alright,
  }) async {
    for (var i = 0; i < 20; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 20)),
      );
      await tester.pump(const Duration(milliseconds: 16));
      expect(alright(), isTrue, reason: 'frame $i showed another page');
    }
  }

  bool onlyAlex() {
    final screens = find.byType(SignedInScreen).evaluate();
    return screens.length == 1 &&
        (screens.single.widget as SignedInScreen).session.record.accountKey ==
            record('Alex').accountKey &&
        find.textContaining('Another task').evaluate().isEmpty;
  }

  final dan = record('Dan');
  RestoreResult locked(AccountSession alex) => RestoreResult(
    sessions: [alex],
    unavailable: [UnavailableAccount(dan, UnavailableReason.accountLocked)],
  );
  RestoreResult signedOut(AccountSession alex) =>
      RestoreResult(sessions: [alex], signedOut: [dan]);

  group('an Open that cannot be saved', () {
    testWidgets('a_failing_save_keeps_the_account_says_so_and_starts_nothing', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      final alex = await adopt(tester, 'Alex');
      writeSelection(account: dan.accountKey);
      final before = selectionFile().readAsStringSync();
      await pump(
        tester,
        locked(alex),
        write: (file, contents) async => throw FileSystemException('SENTINEL'),
      );
      final restores = scripted.restores;

      await tester.tap(button(openAlex));
      await tester.pump();
      expect(onlyAlex(), isTrue, reason: 'straight away, before any save');
      await watch(tester, alright: onlyAlex);

      expect(text(quiet), findsOneWidget);
      expectLiveNotice(tester, quiet);
      semantics.dispose();
      expect(scripted.restores, restores, reason: 'no restore ran');
      expect(selectionFile().readAsStringSync(), before);
      expect(logged, ['selection_write_failed']);
    });

    testWidgets('a_relaunch_after_a_failed_save_applies_the_old_selection', (
      tester,
    ) async {
      final alex = await adopt(tester, 'Alex');
      writeSelection(account: dan.accountKey);
      await pump(
        tester,
        signedOut(alex),
        write: (file, contents) async => throw FileSystemException('SENTINEL'),
      );
      await tester.tap(button(openAlex));
      await elapse(tester);
      expect(text(quiet), findsOneWidget);

      await pump(tester, signedOut(alex));

      expect(text('You were signed out. Sign in again.'), findsOneWidget);
      expect(find.byTooltip('Account'), findsNothing);
    });
  });

  group('an explicit choice and a start that is still running', () {
    testWidgets('open_before_a_retry_finishes_drops_the_late_restore', (
      tester,
    ) async {
      final alex = await adopt(tester, 'Alex');
      writeSelection(account: dan.accountKey);
      await pump(
        tester,
        locked(alex),
        write: (file, contents) async => throw FileSystemException('SENTINEL'),
      );
      final restores = scripted.restores;

      scripted.gate = Completer<void>();
      await tester.tap(tryAgain());
      await tester.tap(button(openAlex));
      await tester.pump();
      expect(onlyAlex(), isTrue);
      scripted.gate!.complete();
      await watch(tester, alright: onlyAlex);

      expect(scripted.restores, restores + 1, reason: 'the one retry ran');
      expect(text(quiet), findsOneWidget);
    });

    testWidgets('open_before_a_retry_finishes_with_a_working_save', (
      tester,
    ) async {
      final alex = await adopt(tester, 'Alex');
      writeSelection(account: dan.accountKey);
      // The save is real file I/O on the app's own time: wait for the write of the account that
      // was opened, not for a while, and then watch that the late restore leaves it alone.
      var saved = false;
      await pump(
        tester,
        locked(alex),
        write: (file, contents) async {
          await writeSelectionFile(file, contents);
          saved = saved || contents.contains(alex.record.accountKey);
        },
      );

      scripted.gate = Completer<void>();
      await tester.tap(tryAgain());
      await tester.tap(button(openAlex));
      await tester.pump();
      scripted.gate!.complete();
      await watch(tester, alright: onlyAlex);
      await settleOrFail(
        tester,
        done: () => saved,
        what: 'the save of the opened account',
      );
      await watch(tester, alright: onlyAlex);

      expect(stored()['account'], alex.record.accountKey);
    });

    for (final fail in [true, false]) {
      testWidgets('try_again_while_an_open_saves_does_nothing_fail_$fail', (
        tester,
      ) async {
        final alex = await adopt(tester, 'Alex');
        writeSelection(account: dan.accountKey);
        final gate = Completer<void>();
        await pump(tester, locked(alex), write: save(gate, fail));
        final restores = scripted.restores;

        await tester.tap(button(openAlex));
        await tester.tap(tryAgain());
        await tester.pump();
        expect(onlyAlex(), isTrue);
        gate.complete();
        await watch(tester, alright: onlyAlex);

        expect(scripted.restores, restores, reason: 'no extra restore');
        expect(text(quiet).evaluate().isNotEmpty, fail);
      });
    }

    testWidgets('another_address_while_an_open_saves_is_ignored', (
      tester,
    ) async {
      final alex = await adopt(tester, 'Alex');
      writeSelection(account: dan.accountKey);
      final gate = Completer<void>();
      await pump(tester, signedOut(alex), write: save(gate, false));

      await tester.tap(button(openAlex));
      await tester.tap(button('Use a different address'));
      await tester.pump();
      gate.complete();
      await watch(
        tester,
        alright: () => find.text('Find your Stube').evaluate().isEmpty,
      );

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    });

    testWidgets('coming_back_from_the_address_screen_asks_nothing', (
      tester,
    ) async {
      final alex = await adopt(tester, 'Alex');
      writeSelection(account: dan.accountKey);
      final before = selectionFile().readAsStringSync();
      await pump(tester, signedOut(alex));
      final restores = scripted.restores;

      await tester.tap(button('Use a different address'));
      await tester.pump();
      expect(text('Find your Stube'), findsOneWidget);
      await tester.binding.handlePopRoute();
      await watch(
        tester,
        alright: () => find.byType(StubeLoading).evaluate().isEmpty,
      );

      expect(text('You were signed out. Sign in again.'), findsOneWidget);
      expect(button(openAlex), findsOneWidget);
      expect(scripted.restores, restores, reason: 'no restore on the way back');
      expect(selectionFile().readAsStringSync(), before);
    });
  });
}
