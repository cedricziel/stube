import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/account_selection.dart' show writeSelectionFile;
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';

import 'support/app_fixture.dart';

const _second = 'https://second.example.org';

/// Sessions whose restore answers what the test scripts.
class _Scripted extends AccountSessions {
  _Scripted(this.result, Directory base, SecretStore secrets, this.onRestore)
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
      );

  final RestoreResult result;
  final VoidCallback? onRestore;

  @override
  Future<RestoreResult> restore(List<Server> servers) async {
    onRestore?.call();
    return result;
  }
}

/// Holds the production atomic write until the test has inspected the open account.
class _PendingChoice {
  final started = Completer<void>();
  final release = Completer<void>();
  final saved = Completer<void>();

  Future<void> write(File file, String contents) async {
    started.complete();
    await release.future;
    await writeSelectionFile(file, contents);
    saved.complete();
  }
}

final _shownSecond = _second.replaceFirst('https://', '');
final shownHome = home.replaceFirst('https://', '');

void main() {
  late Phone phone;
  late AccountSession base;

  setUp(() async {
    phone = await Phone.create();
  });
  tearDown(() => phone.dispose());

  File selectionFile() => File('${phone.accounts.path}/selection.json');

  void writeSelection(String? account) {
    phone.accounts.createSync(recursive: true);
    selectionFile().writeAsStringSync(
      jsonEncode({'account': account, 'pendingServer': null}),
    );
  }

  Map<String, Object?> stored() =>
      jsonDecode(selectionFile().readAsStringSync()) as Map<String, Object?>;

  /// A session with [name] and [email] on [origin]; its subject is [id].
  AccountSession live(
    String id, {
    String? name,
    String? email,
    String origin = home,
  }) => AccountSession(
    record: AccountRecord(
      server: Uri.parse(origin),
      accountId: 'stube:identity:account:$id',
      name: name,
      email: email,
    ),
    server: base.server,
    tokens: base.tokens,
  );

  AccountRecord gone(String id, {String origin = 'https://gone.example'}) =>
      AccountRecord(
        server: Uri.parse(origin),
        accountId: 'stube:identity:account:$id',
        name: id,
      );

  Future<void> pump(
    WidgetTester tester,
    RestoreResult result, {
    Future<void> Function(File file, String contents)? selectionWrite,
    VoidCallback? onRestore,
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
        createSessions: (b) => _Scripted(result, b, phone.secrets, onRestore),
        selectionWrite: selectionWrite,
      ),
    );
    await settle(tester);
  }

  Future<void> startWithBase(WidgetTester tester) async {
    await real(tester, () => phone.seed(signIn: false));
    final result = await real(
      tester,
      () => phone.sessions().adopt(serverAt(home), signedIn()),
    );
    base = (result as SessionAdopted).session;
  }

  Finder button(String label) => find.widgetWithText(TextButton, label);

  Future<void> openAndSave(
    WidgetTester tester,
    Finder button,
    _PendingChoice choice,
    String name,
  ) async {
    final prior = stored();
    await tester.tap(button);
    try {
      await settleOrFail(
        tester,
        done: () => choice.started.isCompleted,
        what: 'the selection write to start',
      );
      expect(find.bySemanticsLabel('Account, $name'), findsOneWidget);
      expect(stored(), prior, reason: 'the atomic write is still held');
    } finally {
      choice.release.complete();
    }
    await settleOrFail(
      tester,
      done: () => choice.saved.isCompleted,
      what: 'the selection file to be replaced',
    );
  }

  /// Every label the semantics tree speaks.
  Iterable<String> spoken(WidgetTester tester) sync* {
    final out = <String>[];
    void walk(SemanticsNode node) {
      out
        ..add(node.label)
        ..add(node.value)
        ..add(node.hint);
      node.visitChildren((child) {
        walk(child);
        return true;
      });
    }

    walk(
      tester
          .binding
          .renderViews
          .first
          .owner!
          .semanticsOwner!
          .rootSemanticsNode!,
    );
    yield* out;
  }

  group('a selected account that is not live', () {
    testWidgets('every_live_account_is_offered_in_restore_order', (
      tester,
    ) async {
      await startWithBase(tester);
      final alex = live('alex', name: 'Alex');
      final bea = live('bea', name: 'Bea', origin: _second);
      final cy = live('cy', name: 'Cy');
      final dan = gone('dan', origin: home);
      writeSelection(dan.accountKey);
      final before = selectionFile().readAsStringSync();
      final choice = _PendingChoice();

      final restored = RestoreResult(
        sessions: [alex, bea, cy],
        unavailable: [UnavailableAccount(dan, UnavailableReason.pendingAdopt)],
      );
      await pump(tester, restored, selectionWrite: choice.write);

      final labels = [
        'Open Alex on $shownHome',
        'Open Bea on $_shownSecond',
        'Open Cy on $shownHome',
      ];
      final tops = [for (final l in labels) tester.getTopLeft(button(l)).dy];
      expect(tops, [...tops]..sort(), reason: 'restore order, top to bottom');
      expect(selectionFile().readAsStringSync(), before, reason: 'none taken');

      await openAndSave(tester, button(labels[2]), choice, 'Cy');
      expect(stored(), {
        'account': cy.record.accountKey,
        'pendingServer': null,
      });

      await pump(tester, restored);
      expect(find.bySemanticsLabel('Account, Cy'), findsOneWidget);
    });

    testWidgets('the_unknown_server_page_offers_them_too', (tester) async {
      await startWithBase(tester);
      final alex = live('alex', name: 'Alex');
      final bea = live('bea', name: 'Bea');
      final dan = gone('dan');
      final choice = _PendingChoice();
      writeSelection(dan.accountKey);

      await pump(
        tester,
        RestoreResult(sessions: [alex, bea], signedOut: [dan]),
        selectionWrite: choice.write,
      );

      expect(
        find.text(
          "This account's server isn't saved on this phone. "
          'Enter its address to sign in again.',
        ),
        findsOneWidget,
      );
      expect(button('Open Alex on $shownHome'), findsOneWidget);
      expect(button('Open Bea on $shownHome'), findsOneWidget);

      await openAndSave(
        tester,
        button('Open Bea on $shownHome'),
        choice,
        'Bea',
      );
      expect(stored()['account'], bea.record.accountKey);
    });

    testWidgets('identical_accounts_remain_ambiguous_without_any_id_or_order', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      await startWithBase(tester);
      final one = live('one', name: 'Alex');
      final two = live('two', name: 'Alex');
      final dan = gone('dan', origin: home);
      writeSelection(dan.accountKey);

      await pump(
        tester,
        RestoreResult(
          sessions: [one, two],
          unavailable: [
            UnavailableAccount(dan, UnavailableReason.pendingAdopt),
          ],
        ),
      );

      final label = 'Open Alex on $shownHome';
      expect(button(label), findsNWidgets(2));
      for (final choice in tester.widgetList<TextButton>(button(label))) {
        expect(choice.onPressed, isNull);
      }
      expect(find.textContaining('cannot be distinguished'), findsNWidgets(2));
      for (final said in [
        ...spoken(tester),
        ...find
            .byType(Text)
            .evaluate()
            .map((e) => (e.widget as Text).data ?? ''),
      ]) {
        expect(said, isNot(contains('stube:identity')));
        expect(said, isNot(contains(one.record.accountKey)));
        expect(said, isNot(contains(two.record.accountKey)));
        expect(said, isNot(contains('(account ')));
      }
      expect(stored()['account'], dan.accountKey);
      semantics.dispose();
    });

    testWidgets(
      'recovery_choice_semantics_tap_selects_exactly_once_and_keeps_ambiguous_rows_disabled',
      (tester) async {
        final semantics = tester.ensureSemantics();
        await startWithBase(tester);
        final unique = live(
          'unique',
          name: 'Alex',
          email: 'unique@example.org',
        );
        final unavailable = gone('unavailable');
        writeSelection(unavailable.accountKey);

        var selectionAttempts = 0;
        final writeCompleted = Completer<void>();
        await pump(
          tester,
          RestoreResult(
            sessions: [
              live('shared-one', name: 'Alex', email: 'shared@example.org'),
              live('shared-two', name: 'Alex', email: 'shared@example.org'),
              unique,
            ],
            unavailable: [
              UnavailableAccount(unavailable, UnavailableReason.pendingAdopt),
            ],
          ),
          selectionWrite: (file, contents) async {
            selectionAttempts++;
            await file.writeAsString(contents);
            if (!writeCompleted.isCompleted) writeCompleted.complete();
          },
        );

        final sharedLabel = 'Open Alex on $shownHome';
        final uniqueLabel = 'Open Alex (unique@example.org) on $shownHome';
        expect(button(sharedLabel), findsNWidgets(2));
        expect(
          find.textContaining('cannot be distinguished'),
          findsNWidgets(2),
        );
        final ambiguous = tester
            .getSemantics(button(sharedLabel).first)
            .getSemanticsData();
        expect(ambiguous.hasAction(SemanticsAction.tap), isFalse);
        expect(ambiguous.hint, contains('cannot be distinguished'));

        final choice = button(uniqueLabel);
        await tester.ensureVisible(choice);
        final choiceSemantics = tester.getSemantics(choice);
        expect(choiceSemantics.label, uniqueLabel);
        expect(
          choiceSemantics.getSemanticsData().hasAction(SemanticsAction.tap),
          isTrue,
        );
        tester.binding.renderViews.first.owner!.semanticsOwner!.performAction(
          choiceSemantics.id,
          SemanticsAction.tap,
        );
        await settle(tester, done: () => writeCompleted.isCompleted);
        expect(writeCompleted.isCompleted, isTrue, reason: 'write completed');
        expect(selectionAttempts, 1);
        expect(stored()['account'], unique.record.accountKey);

        semantics.dispose();
      },
    );

    testWidgets(
      'a_locked_account_can_retry_after_other_choices_scroll_at_compact_scale',
      (tester) async {
        tester.view.physicalSize = const Size(320, 640);
        tester.view.devicePixelRatio = 1;
        tester.platformDispatcher.textScaleFactorTestValue = 2;
        addTearDown(tester.view.reset);
        addTearDown(tester.platformDispatcher.clearAllTestValues);
        await startWithBase(tester);
        final locked = gone('locked');
        writeSelection(locked.accountKey);
        var restoreCalls = 0;
        await pump(
          tester,
          RestoreResult(
            sessions: [
              for (final name in ['Alex', 'Bea', 'Cy', 'Dee', 'Eli', 'Fran'])
                live(name, name: name),
            ],
            unavailable: [
              UnavailableAccount(locked, UnavailableReason.accountLocked),
            ],
          ),
          onRestore: () => restoreCalls++,
        );
        final retry = find.widgetWithText(FilledButton, 'Try again');
        await tester.ensureVisible(retry);
        expect(retry.hitTestable(), findsOneWidget);
        await tester.tap(retry);
        await settle(tester, done: () => restoreCalls == 2);
        expect(restoreCalls, 2);
        expect(tester.takeException(), isNull);
      },
    );

    testWidgets(
      'other_account_recovery_exit_stays_hit_testable_after_scroll_at_compact_scale',
      (tester) async {
        tester.view.physicalSize = const Size(320, 640);
        tester.view.devicePixelRatio = 1;
        tester.platformDispatcher.textScaleFactorTestValue = 2;
        addTearDown(tester.view.reset);
        addTearDown(tester.platformDispatcher.clearAllTestValues);
        await startWithBase(tester);
        final dan = gone('dan', origin: home);
        writeSelection(dan.accountKey);

        await pump(
          tester,
          RestoreResult(
            sessions: [
              for (final name in ['Alex', 'Bea', 'Cy', 'Dee', 'Eli', 'Fran'])
                live(name, name: name),
            ],
            unavailable: [
              UnavailableAccount(dan, UnavailableReason.pendingAdopt),
            ],
          ),
        );

        expect(tester.takeException(), isNull);
        final recoveryExit = find.text('Use a different address');
        await tester.ensureVisible(recoveryExit);
        expect(recoveryExit.hitTestable(), findsOneWidget);
        await tester.tap(recoveryExit);
        await settle(tester);
        expect(find.text('Find your Stube'), findsOneWidget);
      },
    );

    testWidgets('a_label_says_name_then_email_then_the_server', (tester) async {
      await startWithBase(tester);
      final dan = gone('dan', origin: home);
      writeSelection(dan.accountKey);

      await pump(
        tester,
        RestoreResult(
          sessions: [
            live('a', name: 'Alex', email: 'alex@example.org'),
            live('b', name: 'Bea', email: 'Bea'),
            live('c', email: 'cy@example.org'),
            live('d'),
            live('e'),
          ],
          unavailable: [
            UnavailableAccount(dan, UnavailableReason.pendingAdopt),
          ],
        ),
      );

      expect(button('Open Alex on $shownHome'), findsOneWidget);
      expect(button('Open Bea on $shownHome'), findsOneWidget);
      expect(
        button('Open Account (cy@example.org) on $shownHome'),
        findsOneWidget,
      );
      expect(button('Open Account on $shownHome'), findsNWidgets(2));
    });
  });
}
