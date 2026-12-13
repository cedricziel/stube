import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';

import 'support/app_fixture.dart';

const _second = 'https://second.example.org';

class _Restored extends AccountSessions {
  _Restored(Directory base, SecretStore secrets, this.result)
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
  var writes = 0;
  setUp(() async => phone = await Phone.create());
  tearDown(() => phone.dispose());
  File selectionFile() => File('${phone.accounts.path}/selection.json');
  Map<String, Object?> stored() =>
      jsonDecode(selectionFile().readAsStringSync()) as Map<String, Object?>;
  AccountSession account(
    String id, {
    String origin = home,
    String? name,
    String? email,
    String? household,
    String? rawServer,
  }) {
    final server = serverAt(origin, name: 'Family server');
    return AccountSession(
      record: AccountRecord(
        server: Uri.parse(rawServer ?? origin),
        accountId: 'stube:identity:account:$id',
        name: name,
        email: email,
        household: household,
      ),
      server: server,
      tokens: base.tokens,
    );
  }

  Future<void> start(
    WidgetTester tester,
    List<AccountSession> accounts, {
    List<UnavailableAccount> unavailable = const [],
    bool unreadable = false,
    bool failWrite = false,
  }) async {
    phone.accounts.createSync(recursive: true);
    if (unreadable) {
      if (selectionFile().existsSync()) selectionFile().deleteSync();
      Directory(selectionFile().path).createSync();
    } else {
      selectionFile().writeAsStringSync(
        jsonEncode({
          'account': accounts.first.record.accountKey,
          'pendingServer': null,
        }),
      );
    }
    writes = 0;
    await tester.pumpWidget(
      StubeApp(
        httpClient: silentNetwork(),
        openStorage: phone.open,
        secrets: phone.secrets,
        lockTimeout: const Duration(milliseconds: 200),
        selectionWrite: (file, contents) async {
          writes++;
          if (failWrite) throw const SelectionWriteException();
          await file.writeAsString(contents);
        },
        createSessions: (folder) => _Restored(
          folder,
          phone.secrets,
          RestoreResult(sessions: accounts, unavailable: unavailable),
        ),
      ),
    );
    await settle(tester);
    await elapse(tester);
  }

  Future<List<AccountSession>> pair(WidgetTester tester) async {
    base = (await real(
      tester,
      () => phone.seed(servers: [serverAt(home), serverAt(_second)]),
    ))!;
    return [
      account('alex', name: 'Alex'),
      account('bea', origin: _second, name: 'Bea'),
    ];
  }

  Future<void> picker(WidgetTester tester) async {
    await tester.tap(find.widgetWithText(TextButton, 'Switch account'));
    await tester.pumpAndSettle();
  }

  String label(String who, [String origin = home]) => '$who on $origin';
  String semanticsText(WidgetTester tester) => tester
      .binding
      .renderViews
      .first
      .owner!
      .semanticsOwner!
      .rootSemanticsNode!
      .toStringDeep();
  testWidgets('explicit_choice_and_cancel_preserve_selection', (tester) async {
    final [alex, bea] = await pair(tester);
    await start(tester, [alex, bea]);
    final before = selectionFile().readAsStringSync();
    await picker(tester);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.text('Signed in as Alex'), findsOneWidget);
    expect(selectionFile().readAsStringSync(), before);

    await picker(tester);
    await tester.tap(find.text(label('Bea', _second)));
    await settle(
      tester,
      done: () => find.text('Signed in as Bea').evaluate().isNotEmpty,
    );
    await elapse(tester);
    expect(find.text('Signed in as Bea'), findsOneWidget);
    expect(stored()['account'], bea.record.accountKey);
  });

  testWidgets('unavailable_and_unreadable_choices_keep_current_account', (
    tester,
  ) async {
    final [alex, bea] = await pair(tester);
    final dana = account('dana', origin: _second, name: 'Dana').record;
    await start(
      tester,
      [alex],
      unavailable: [
        UnavailableAccount(dana, UnavailableReason.keystoreUnavailable),
      ],
    );
    final before = selectionFile().readAsStringSync();
    await picker(tester);
    final unavailable = label('Dana', _second);
    await tester.tap(find.text(unavailable));
    expect(find.text('Signed in as Alex'), findsOneWidget);
    expect(selectionFile().readAsStringSync(), before);
    expect(
      find.text("This account isn't available right now."),
      findsOneWidget,
    );
    await tester.pumpWidget(const SizedBox());
    await start(tester, [alex, bea], unreadable: true);
    await picker(tester);
    await tester.tap(find.text(label('Bea', _second)));
    await tester.pumpAndSettle();
    await elapse(tester);
    expect(find.text('Signed in as Alex'), findsOneWidget);
    expect(
      find.text(
        "Couldn't read the saved account choice. This account wasn't switched.",
      ),
      findsOneWidget,
    );
    expect(writes, 0);
  });

  testWidgets('selection_write_failure_keeps_target_and_notice', (
    tester,
  ) async {
    final [alex, bea] = await pair(tester);
    await start(tester, [alex, bea], failWrite: true);
    await picker(tester);
    await tester.tap(find.text(label('Bea', _second)));
    await tester.pumpAndSettle();
    await elapse(tester);
    expect(find.text('Signed in as Bea'), findsOneWidget);
    expect(
      find.textContaining("This phone couldn't save which account to open"),
      findsOneWidget,
    );
    expect(stored()['account'], alex.record.accountKey);
  });

  testWidgets('email_disambiguation_privacy_and_compact_accessibility', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(640, 1280);
    tester.view.devicePixelRatio = 2;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    final semantics = tester.ensureSemantics();
    await pair(tester);
    final alex = account(
      'SECRET_ACCOUNT_CURRENT',
      name: 'Alex',
      email: 'alex-one@example.org',
      household: 'stube:identity:household:SECRET_HOUSEHOLD',
      rawServer: 'https://uri-user:uri-password@home.example.org/private-path?access_token=query-token#fragment-token',
    );
    final other = account(
      'SECRET_ACCOUNT_OTHER',
      name: 'Alex',
      email: 'alex-two@example.org',
    );
    final duplicate = account(
      'duplicate',
      name: 'Alex',
      email: 'alex-one@example.org',
    );
    final bea = account(
      'bea',
      origin: _second,
      name: 'Bea',
      email: 'bea@example.org',
    );
    await start(tester, [alex, other, duplicate, bea]);
    final mainText = find
        .byType(Text)
        .evaluate()
        .map((e) => (e.widget as Text).data ?? '')
        .join('\n');
    final mainSemantics = semanticsText(tester);
    await picker(tester);

    final distinct = label('Alex (alex-two@example.org)');
    final ambiguous = label('Alex (alex-one@example.org)');
    final sheet = find.byType(Scrollable).last;
    for (final choice in [distinct, ambiguous, label('Bea', _second)]) {
      await tester.scrollUntilVisible(find.text(choice), 80, scrollable: sheet);
      expect(find.text(choice), findsOneWidget);
      expect(
        tester
            .getSize(
              find.ancestor(
                of: find.text(choice),
                matching: find.byType(ListTile),
              ),
            )
            .height,
        greaterThanOrEqualTo(48),
      );
    }
    expect(find.text('bea@example.org'), findsNothing);
    final explanation =
        'This account looks like another saved account and cannot be distinguished.';
    await tester.scrollUntilVisible(
      find.text(explanation),
      80,
      scrollable: sheet,
    );
    expect(semanticsText(tester), contains('cannot be'));
    expect(tester.takeException(), isNull);
    expect(
      tester.getSize(find.widgetWithText(TextButton, 'Switch account')).height,
      greaterThanOrEqualTo(48),
    );
    final allText =
        '$mainText\n${find.byType(Text).evaluate().map((e) => (e.widget as Text).data ?? '').join('\n')}';
    final spoken = semanticsText(tester);
    final visible = '$allText\n$mainSemantics\n$spoken';
    expect(
      visible,
      isNot(
        contains(
          RegExp(
            [
              'uri-user',
              'uri-password',
              'private-path',
              'query-token',
              'fragment-token',
              'SECRET_ACCOUNT_CURRENT',
              'SECRET_ACCOUNT_OTHER',
              'stube:identity:household:SECRET_HOUSEHOLD',
              'SECRET_HOUSEHOLD',
            ].join('|'),
          ),
        ),
      ),
    );
    expect(mainSemantics, contains(home));
    expect(spoken, contains(home));
    expect(spoken, contains('This account looks like another saved account'));
    semantics.dispose();
  });
}
