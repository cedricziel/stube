import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:photos/app_storage.dart';
import 'package:photos/import/share_import_setup.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'import/share_intake_support.dart' show FakeBridge;
import 'support/app_fixture.dart';

const _second = 'https://second.example.org';
const _third = 'https://third.example.org';

/// Sessions whose restore answers what the test scripts, so each result can be shown without
/// arranging the files that would produce it.
class _Scripted extends AccountSessions {
  _Scripted(this.result, Directory base, SecretStore secrets, [this.first])
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
      );

  final RestoreResult result;

  /// What the first restores answer instead of [result].
  final List<RestoreResult>? first;
  final restored = <List<Server>>[];

  /// While set, a restore answers only once it is completed.
  Completer<void>? gate;

  @override
  Future<RestoreResult> restore(List<Server> servers) async {
    restored.add(servers);
    await gate?.future;
    final early = first;
    return early != null && restored.length <= early.length
        ? early[restored.length - 1]
        : result;
  }
}

AccountRecord _record(String origin, [String account = 'alex']) =>
    AccountRecord(
      server: Uri.parse(origin),
      accountId: 'stube:identity:account:$account',
    );

UnavailableAccount _unavailable(
  UnavailableReason reason, [
  String origin = home,
  String account = 'alex',
]) => UnavailableAccount(_record(origin, account), reason);

final shownHome = home.replaceFirst('https://', '');

void main() {
  late Phone phone;

  setUp(() async => phone = await Phone.create());
  tearDown(() => phone.dispose());

  /// Opens the app over [result]; the server list holds [servers].
  Future<_Scripted> pumpResult(
    WidgetTester tester,
    RestoreResult result, {
    List<Server>? servers,
    http.Client? network,
    List<RestoreResult>? first,
    bool waitForLock = true,
  }) async {
    await real(
      tester,
      () => phone.seed(servers: servers ?? [serverAt(home)], signIn: false),
    );
    _Scripted? made;
    await tester.pumpWidget(
      StubeApp(
        httpClient: network ?? silentNetwork(),
        openStorage: phone.open,
        secrets: phone.secrets,
        lockTimeout: const Duration(milliseconds: 200),
        createSessions: (base) =>
            made = _Scripted(result, base, phone.secrets, first),
      ),
    );
    final locked = result.unavailable.any(
      (entry) => entry.reason == UnavailableReason.accountLocked,
    );
    // A lock that is waited for keeps the loading screen: wait for the first answer only.
    await settle(
      tester,
      done: waitForLock ? null : () => made?.restored.isNotEmpty ?? false,
    );
    if (waitForLock && locked) {
      // A lock is waited for before it is said.
      await tester.pump(const Duration(seconds: 31));
      await settle(tester);
    }
    return made!;
  }

  Finder text(String value) => find.text(value);
  Finder button(String label) => find.widgetWithText(FilledButton, label);

  group('a locked account at app start', () {
    const inUse = 'Another task is using your account. Try again in a moment.';
    final locked = RestoreResult(
      unavailable: [_unavailable(UnavailableReason.accountLocked)],
    );

    Future<void> wait(WidgetTester tester, int seconds) async {
      for (var i = 0; i < seconds; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 10)),
        );
        await tester.pump(const Duration(seconds: 1));
      }
    }

    testWidgets('opens_by_itself_once_the_lock_is_free', (tester) async {
      final session = await real(tester, () => phone.seed());
      await tester.pumpWidget(const SizedBox());
      final sessions = await pumpResult(
        tester,
        RestoreResult(sessions: [session!]),
        first: [locked, locked],
        waitForLock: false,
      );
      expect(text(inUse), findsNothing);

      await wait(tester, 5);

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(sessions.restored, hasLength(3));
    });

    testWidgets('says_so_only_after_half_a_minute', (tester) async {
      final sessions = await pumpResult(tester, locked, waitForLock: false);
      await wait(tester, 20);
      expect(text(inUse), findsNothing);

      await wait(tester, 11);

      expect(text(inUse), findsOneWidget);
      expect(button('Try again'), findsOneWidget);
      final asked = sessions.restored.length;
      await wait(tester, 10);
      expect(sessions.restored, hasLength(asked));
    });

    testWidgets('coming_to_the_front_keeps_waiting', (tester) async {
      await pumpResult(tester, locked, waitForLock: false);
      await wait(tester, 10);

      for (final state in [
        AppLifecycleState.inactive,
        AppLifecycleState.hidden,
        AppLifecycleState.paused,
        AppLifecycleState.hidden,
        AppLifecycleState.inactive,
        AppLifecycleState.resumed,
      ]) {
        tester.binding.handleAppLifecycleStateChanged(state);
      }
      await wait(tester, 10);

      expect(text(inUse), findsNothing);
    });

    testWidgets('a_round_that_answers_too_late_changes_nothing', (
      tester,
    ) async {
      // Sharing into Photos is set up, so a round that is taken in tells the
      // phone which accounts there still are.
      platform(TargetPlatform.android);
      const channel = MethodChannel('dev.stube.photos/share_notice');
      final told = <String>[];
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, (
        call,
      ) async {
        told.add(call.method);
        return null;
      });
      addTearDown(
        () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          channel,
          null,
        ),
      );
      await real(
        tester,
        () => phone.seed(servers: [serverAt(home)], signIn: false),
      );
      final answer = Completer<void>();
      _Scripted? made;
      await tester.pumpWidget(
        StubeApp(
          httpClient: silentNetwork(),
          openStorage: phone.open,
          secrets: phone.secrets,
          lockTimeout: const Duration(milliseconds: 200),
          shareImport: ShareImportSetup(
            bridge: FakeBridge(),
            photosModuleOn: (_) => true,
          ),
          createSessions: (base) =>
              made = _Scripted(locked, base, phone.secrets)..gate = answer,
        ),
      );
      await settle(tester, done: () => made?.restored.isNotEmpty ?? false);

      // Something newer: the app that asked is gone.
      await tester.pumpWidget(const SizedBox());
      answer.complete();
      await wait(tester, 5);

      expect(told, isNot(contains('retain')));
      expect(made!.restored, hasLength(1));
    });

    testWidgets('leaving_ends_the_retries', (tester) async {
      final sessions = await pumpResult(tester, locked, waitForLock: false);
      final asked = sessions.restored.length;

      await tester.pumpWidget(const SizedBox());
      await wait(tester, 10);

      expect(sessions.restored, hasLength(asked));
    });
  });

  group('which screen wins', () {
    testWidgets('a_live_session_beats_everything_else', (tester) async {
      final session = await real(tester, () => phone.seed());
      await tester.pumpWidget(const SizedBox());
      await pumpResult(
        tester,
        RestoreResult(
          sessions: [session!],
          signedOut: [_record(home, 'a')],
          unavailable: [_unavailable(UnavailableReason.recordInvalid)],
          unreadableEntries: 2,
        ),
      );

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    });

    testWidgets('busy_or_unreadable_storage_beats_a_sign_in', (tester) async {
      await pumpResult(
        tester,
        RestoreResult(storage: RestoreStorage.busy, signedOut: [_record(home)]),
      );

      expect(
        text(
          'Another task is using your saved accounts. Try again in a moment.',
        ),
        findsOneWidget,
      );
      expect(button('Sign in'), findsNothing);
    });

    testWidgets(
      'a_signed_out_account_beats_unavailable_ones_whatever_their_order',
      (tester) async {
        await pumpResult(
          tester,
          RestoreResult(
            unavailable: [
              _unavailable(UnavailableReason.pendingAdopt, home, 'a'),
              _unavailable(UnavailableReason.keystoreUnavailable, home, 'b'),
            ],
            signedOut: [_record(_second)],
          ),
          servers: [serverAt(home), serverAt(_second)],
        );

        expect(
          text('Sign in to ${shownAddress(Uri.parse(_second))}'),
          findsOneWidget,
        );
        expect(text('You were signed out. Sign in again.'), findsOneWidget);
      },
    );

    testWidgets('of_two_signed_out_accounts_the_first_wins', (tester) async {
      await pumpResult(
        tester,
        RestoreResult(signedOut: [_record(_second, 'a'), _record(home, 'b')]),
        servers: [serverAt(home), serverAt(_second)],
      );

      expect(
        text('Sign in to ${shownAddress(Uri.parse(_second))}'),
        findsOneWidget,
      );
    });

    testWidgets('a_sign_in_that_one_tap_fixes_beats_an_earlier_other_entry', (
      tester,
    ) async {
      await pumpResult(
        tester,
        RestoreResult(
          unavailable: [
            _unavailable(UnavailableReason.keystoreUnavailable, home, 'a'),
            _unavailable(UnavailableReason.pendingAdopt, _second, 'b'),
          ],
        ),
        servers: [serverAt(home), serverAt(_second)],
      );

      expect(
        text('Sign in to ${shownAddress(Uri.parse(_second))}'),
        findsOneWidget,
      );
      expect(
        text("Your last sign-in didn't finish. Sign in again."),
        findsOneWidget,
      );
    });

    testWidgets('among_other_entries_the_first_in_restore_order_wins', (
      tester,
    ) async {
      await pumpResult(
        tester,
        RestoreResult(
          unavailable: [
            _unavailable(UnavailableReason.storageUnavailable, home, 'a'),
            _unavailable(UnavailableReason.recordInvalid, home, 'b'),
          ],
        ),
      );

      expect(
        text("Couldn't read your saved accounts from this phone. Try again."),
        findsOneWidget,
      );
    });

    testWidgets('unavailable_entries_beat_unreadable_data', (tester) async {
      await pumpResult(
        tester,
        RestoreResult(
          unreadableEntries: 1,
          unavailable: [_unavailable(UnavailableReason.accountLocked)],
        ),
      );

      expect(
        text('Another task is using your account. Try again in a moment.'),
        findsOneWidget,
      );
    });

    testWidgets('unreadable_data_alone_never_connects_silently', (
      tester,
    ) async {
      await pumpResult(tester, const RestoreResult(unreadableEntries: 1));

      expect(text('Find your Stube'), findsOneWidget);
      expect(
        text("Some saved account data on this phone couldn't be read."),
        findsOneWidget,
      );
    });

    testWidgets('nothing_at_all_connects_without_a_note', (tester) async {
      await pumpResult(tester, const RestoreResult());

      expect(text('Find your Stube'), findsOneWidget);
      expect(find.textContaining("couldn't"), findsNothing);
    });

    testWidgets(
      'a_signed_out_account_without_its_server_asks_for_the_address',
      (tester) async {
        await pumpResult(tester, RestoreResult(signedOut: [_record(_third)]));

        expect(text('Find your Stube'), findsOneWidget);
        expect(
          text(
            "This account's server isn't saved on this phone. Enter its address to sign in again.",
          ),
          findsOneWidget,
        );
      },
    );
  });

  group('each reason an account is unavailable', () {
    const setupChanged =
        "This server's sign-in setup is not the one you signed in to, so the "
        "app won't use it. Check the address.";
    const unknownServer =
        "This account's server isn't saved on this phone. Enter its address "
        'to sign in again.';
    const keystore =
        "Couldn't read your saved sign-in from this phone. Try again.";

    // reason, the account's server, the heading shown, the note under it, the button that fixes it
    final cases =
        <(String, UnavailableReason, String, String, String, String?)>[
          (
            'not_saved_asks_for_the_address',
            UnavailableReason.serverNotConfigured,
            _third,
            'Find your Stube',
            unknownServer,
            null,
          ),
          (
            'saved_but_unchecked_says_so',
            UnavailableReason.serverNotConfigured,
            home,
            "Couldn't check $shownHome right now. Try again.",
            '',
            'Try again',
          ),
          (
            'record_invalid_asks_for_the_address',
            UnavailableReason.recordInvalid,
            home,
            'Find your Stube',
            "A saved account on this phone can't be used. Enter your server address to sign in again.",
            null,
          ),
          (
            'issuer_mismatch_offers_sign_in',
            UnavailableReason.issuerMismatch,
            home,
            'Sign in to ${shownAddress(Uri.parse(home))}',
            setupChanged,
            'Sign in',
          ),
          (
            'endpoint_mismatch_offers_sign_in',
            UnavailableReason.endpointMismatch,
            home,
            'Sign in to ${shownAddress(Uri.parse(home))}',
            setupChanged,
            'Sign in',
          ),
          (
            'mismatch_without_its_server_asks_for_the_address',
            UnavailableReason.issuerMismatch,
            _third,
            'Find your Stube',
            setupChanged,
            null,
          ),
          (
            'pending_with_its_server_offers_sign_in',
            UnavailableReason.pendingAdopt,
            home,
            'Sign in to ${shownAddress(Uri.parse(home))}',
            "Your last sign-in didn't finish. Sign in again.",
            'Sign in',
          ),
          (
            'pending_without_its_server_says_so',
            UnavailableReason.pendingAdopt,
            _third,
            'Find your Stube',
            "Your last sign-in didn't finish, and its server isn't saved on this phone. Enter its address to sign in again.",
            null,
          ),
          (
            'account_locked_offers_try_again',
            UnavailableReason.accountLocked,
            home,
            'Another task is using your account. Try again in a moment.',
            '',
            'Try again',
          ),
          (
            'lock_unavailable_offers_try_again',
            UnavailableReason.lockUnavailable,
            home,
            keystore,
            '',
            'Try again',
          ),
          (
            'keystore_unavailable_offers_try_again',
            UnavailableReason.keystoreUnavailable,
            home,
            keystore,
            '',
            'Try again',
          ),
          (
            'storage_unavailable_offers_try_again',
            UnavailableReason.storageUnavailable,
            home,
            "Couldn't read your saved accounts from this phone. Try again.",
            '',
            'Try again',
          ),
        ];

    for (final (name, reason, origin, heading, note, action) in cases) {
      testWidgets(name, (tester) async {
        await pumpResult(
          tester,
          RestoreResult(unavailable: [_unavailable(reason, origin)]),
        );

        expect(text(heading), findsOneWidget);
        if (note.isNotEmpty) {
          expect(text(note), findsOneWidget);
        }
        if (action != null) {
          expect(button(action), findsOneWidget);
        }
        if (reason == UnavailableReason.serverNotConfigured && origin == home) {
          expect(find.textContaining("isn't saved"), findsNothing);
        }
      });
    }

    test('every_reason_has_a_case', () {
      expect(cases.map((c) => c.$2).toSet(), UnavailableReason.values.toSet());
    });
  });

  group('the backup exclusion is checked once per attempt', () {
    late int checks;
    late bool answer;
    Completer<void>? gate;

    /// An iPhone whose Runner counts the exclusion checks it is asked for and answers [answer].
    void arm() {
      checks = 0;
      answer = false;
      gate = null;
      platform(TargetPlatform.iOS);
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(appStorageChannel, (call) async {
            checks++;
            await gate?.future;
            return answer;
          });
      addTearDown(
        () => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
            .setMockMethodCallHandler(appStorageChannel, null),
      );
    }

    Future<void> pumpApp(WidgetTester tester) async {
      await tester.pumpWidget(
        StubeApp(
          httpClient: silentNetwork(),
          openStorage: phone.open,
          secrets: phone.secrets,
          lockTimeout: const Duration(milliseconds: 200),
        ),
      );
      await settle(tester);
    }

    const refusal =
        "Can't keep your account private on this iPhone right now. Try again.";

    testWidgets('a_refused_launch_checks_once_and_does_not_retry_on_its_own', (
      tester,
    ) async {
      arm();
      await pumpApp(tester);
      await settle(tester);
      await tester.pump(const Duration(seconds: 5));

      expect(text(refusal), findsOneWidget);
      expect(checks, 1);
    });

    testWidgets('one_tap_on_try_again_checks_once_more', (tester) async {
      arm();
      await pumpApp(tester);

      await tester.tap(button('Try again'));
      await settle(tester);

      expect(text(refusal), findsOneWidget);
      expect(checks, 2);
    });

    testWidgets('a_double_tap_checks_once', (tester) async {
      arm();
      await pumpApp(tester);
      gate = Completer<void>();

      await tester.tap(button('Try again'));
      await tester.tap(button('Try again'), warnIfMissed: false);
      gate!.complete();
      await settle(tester);

      expect(checks, 2);
    });

    testWidgets('nothing_to_tap_while_the_launch_is_checking', (tester) async {
      arm();
      gate = Completer<void>();
      await tester.pumpWidget(
        StubeApp(
          httpClient: silentNetwork(),
          openStorage: phone.open,
          secrets: phone.secrets,
        ),
      );
      for (var i = 0; i < 20 && checks == 0; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 25)),
        );
        await tester.pump();
      }

      expect(button('Try again'), findsNothing);
      expect(find.byType(StubeLoading), findsOneWidget);
      expect(checks, 1);

      gate!.complete();
      await settle(tester);
      expect(checks, 1);
    });

    testWidgets('a_granted_try_again_routes_as_usual', (tester) async {
      arm();
      await real(tester, () => phone.seed());
      await pumpApp(tester);
      answer = true;

      await tester.tap(button('Try again'));
      await settle(tester);

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(checks, 2);
    });
  });
}
