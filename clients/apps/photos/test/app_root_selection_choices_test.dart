import 'dart:convert';
import 'dart:io';

import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';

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

  Future<void> pump(WidgetTester tester, RestoreResult result) async {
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
        createSessions: (b) => _Scripted(result, b, phone.secrets),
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

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.tap(finder);
    await settle(
      tester,
      done: () => find.textContaining('Signed in as').evaluate().isNotEmpty,
    );
    await elapse(tester);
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

      await pump(
        tester,
        RestoreResult(
          sessions: [alex, bea, cy],
          unavailable: [
            UnavailableAccount(dan, UnavailableReason.pendingAdopt),
          ],
        ),
      );

      final labels = [
        'Open Alex on $home',
        'Open Bea on $_second',
        'Open Cy on $home',
      ];
      final tops = [for (final l in labels) tester.getTopLeft(button(l)).dy];
      expect(tops, [...tops]..sort(), reason: 'restore order, top to bottom');
      expect(selectionFile().readAsStringSync(), before, reason: 'none taken');

      await tap(tester, button(labels[2]));
      expect(find.text('Signed in as Cy'), findsOneWidget);
      expect(stored(), {
        'account': cy.record.accountKey,
        'pendingServer': null,
      });
    });

    testWidgets('the_unknown_server_page_offers_them_too', (tester) async {
      await startWithBase(tester);
      final alex = live('alex', name: 'Alex');
      final bea = live('bea', name: 'Bea');
      final dan = gone('dan');
      writeSelection(dan.accountKey);

      await pump(
        tester,
        RestoreResult(sessions: [alex, bea], signedOut: [dan]),
      );

      expect(
        find.text(
          "This account's server isn't saved on this phone. "
          'Enter its address to sign in again.',
        ),
        findsOneWidget,
      );
      expect(button('Open Alex on $home'), findsOneWidget);
      expect(button('Open Bea on $home'), findsOneWidget);

      await tap(tester, button('Open Bea on $home'));
      expect(find.text('Signed in as Bea'), findsOneWidget);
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

      final label = 'Open Alex on $home';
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
      'recovery_account_labels_do_not_expose_unneeded_email_or_order_and_only_distinct_choices_open',
      (tester) async {
        tester.view.physicalSize = const Size(320, 640);
        tester.view.devicePixelRatio = 1;
        tester.platformDispatcher.textScaleFactorTestValue = 2;
        addTearDown(tester.view.reset);
        addTearDown(tester.platformDispatcher.clearAllTestValues);
        final semantics = tester.ensureSemantics();
        await startWithBase(tester);
        final sharedOne = live(
          'shared-one',
          name: 'Alex',
          email: 'shared@example.org',
        );
        final sharedTwo = live(
          'shared-two',
          name: 'Alex',
          email: 'shared@example.org',
        );
        final unique = live(
          'unique',
          name: 'Alex',
          email: 'unique@example.org',
        );
        final single = live('single', name: 'Bea', email: 'bea@example.org');
        final unavailable = gone('unavailable');
        writeSelection(unavailable.accountKey);
        final before = selectionFile().readAsStringSync();

        await pump(
          tester,
          RestoreResult(
            sessions: [sharedOne, sharedTwo, unique, single],
            unavailable: [
              UnavailableAccount(unavailable, UnavailableReason.pendingAdopt),
            ],
          ),
        );

        final sharedLabel = 'Open Alex on $home';
        final uniqueLabel = 'Open Alex (unique@example.org) on $home';
        final singleLabel = 'Open Bea on $home';
        expect(button(sharedLabel), findsNWidgets(2));
        expect(button(uniqueLabel), findsOneWidget);
        expect(button(singleLabel), findsOneWidget);
        for (final ambiguous in tester.widgetList<TextButton>(
          button(sharedLabel),
        )) {
          expect(ambiguous.onPressed, isNull);
        }
        expect(
          find.textContaining('cannot be distinguished'),
          findsNWidgets(2),
        );
        expect(
          tester.getSemantics(button(sharedLabel).first).hint,
          contains('cannot be distinguished'),
        );
        expect(find.textContaining('shared@example.org'), findsNothing);
        expect(find.textContaining('bea@example.org'), findsNothing);
        expect(find.textContaining('(account '), findsNothing);
        expect(selectionFile().readAsStringSync(), before);
        final privateKeys = [
          sharedOne.record.accountKey,
          sharedTwo.record.accountKey,
          unique.record.accountKey,
          single.record.accountKey,
          unavailable.accountKey,
        ];
        for (final spokenLabel in spoken(tester)) {
          expect(spokenLabel, isNot(contains('stube:identity')));
          for (final key in privateKeys) {
            expect(spokenLabel, isNot(contains(key)));
          }
        }

        final choice = button(uniqueLabel);
        await tester.ensureVisible(choice);
        expect(tester.getSemantics(choice).label, uniqueLabel);
        await tap(tester, choice);
        expect(stored()['account'], unique.record.accountKey);
        semantics.dispose();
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

      for (final label in [
        'Open Alex on $home',
        'Open Bea on $home',
        'Open Account (cy@example.org) on $home',
        'Open Account on $home',
      ]) {
        expect(
          button(label),
          label == 'Open Account on $home' ? findsNWidgets(2) : findsOneWidget,
          reason: label,
        );
      }
    });

    testWidgets('the_choices_fit_320dp_at_2x_text', (tester) async {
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
            live('a', name: 'Alex', email: 'alex@example.org'),
            live('b', name: 'Bea'),
            live('c', name: 'Cy'),
          ],
          unavailable: [
            UnavailableAccount(dan, UnavailableReason.pendingAdopt),
          ],
        ),
      );

      expect(tester.takeException(), isNull);
      expect(find.byType(TextButton), findsNWidgets(4), reason: '3 + address');
    });
  });
}
