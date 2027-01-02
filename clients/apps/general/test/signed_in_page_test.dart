import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/signed_in_page.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/fixture.dart';

class _Sessions extends AccountSessions {
  _Sessions(Directory base, this.outcome)
    : super(
        base: base,
        secrets: FakeSecrets(),
        hooks: const AccountSignOutHooks.none(),
      );

  final FutureOr<SignOutOutcome> outcome;
  int signOuts = 0;

  @override
  Future<SignOutOutcome> signOut(AccountSession session) async {
    signOuts++;
    return outcome;
  }
}

void main() {
  late Phone phone;
  late AccountSession session;

  setUp(() async {
    phone = await Phone.create();
    session = (await phone.seed())!;
  });

  tearDown(() => phone.dispose());

  Future<void> pump(
    WidgetTester tester,
    AccountSessions sessions,
    void Function(Server, String?) onSignedOut,
  ) => tester.pumpWidget(
    MaterialApp(
      theme: StubeTheme.light(),
      home: SignedInPage(
        session: session,
        sessions: sessions,
        onSignedOut: onSignedOut,
      ),
    ),
  );

  List<MethodCall> clipboard(WidgetTester tester, {bool refuseFirst = false}) {
    final calls = <MethodCall>[];
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method.startsWith('Clipboard.')) {
        calls.add(call);
        if (refuseFirst && calls.length == 1) {
          throw PlatformException(code: 'denied', message: 'private detail');
        }
      }
      return null;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
    );
    return calls;
  }

  testWidgets('copy_server_address_writes_only_the_displayed_origin', (
    tester,
  ) async {
    final calls = clipboard(tester);
    await pump(tester, phone.sessions(), (_, _) {});
    expect(calls, isEmpty);
    await tester.tap(find.byTooltip('Copy server address'));
    await tester.pumpAndSettle();
    expect(calls.single.method, 'Clipboard.setData');
    expect(calls.single.arguments, {'text': 'https://home.example.org'});
    expect(find.text('Server address copied'), findsOneWidget);
  });

  testWidgets('copy_server_address_handles_refusal_and_retry', (tester) async {
    final calls = clipboard(tester, refuseFirst: true);
    await pump(tester, phone.sessions(), (_, _) {});
    await tester.tap(find.byTooltip('Copy server address'));
    await tester.pumpAndSettle();
    expect(find.text("Couldn't copy the server address."), findsOneWidget);
    expect(find.textContaining('private detail'), findsNothing);
    expect(find.text('home.example.org'), findsOneWidget);
    await tester.tap(find.byTooltip('Copy server address'));
    await tester.pumpAndSettle();
    expect(calls, hasLength(2));
    expect(find.text('Server address copied'), findsOneWidget);
  });

  void shareSheet(
    WidgetTester tester,
    Future<String> Function(MethodCall) handle,
  ) {
    const channel = MethodChannel('dev.fluttercommunity.plus/share');
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(channel, handle);
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
  }

  testWidgets('share_server_address_sends_only_origin_once', (tester) async {
    final calls = <MethodCall>[];
    final result = Completer<String>();
    final clipboardCalls = clipboard(tester);
    shareSheet(tester, (call) {
      calls.add(call);
      return result.future;
    });
    await pump(tester, phone.sessions(), (_, _) {});
    final button = find.byTooltip('Share server address');
    final rect = tester.getRect(
      find.ancestor(of: button, matching: find.byType(IconButton)),
    );
    expect(calls, isEmpty);
    await tester.tap(button);
    await tester.pump();
    await tester.tap(button);
    await tester.pump();
    expect(calls.single.method, 'share');
    expect(calls.single.arguments, {
      'text': 'https://home.example.org',
      'originX': rect.left,
      'originY': rect.top,
      'originWidth': rect.width,
      'originHeight': rect.height,
    });
    result.complete('');
    await tester.pumpAndSettle();
    expect(clipboardCalls, isEmpty);
    expect(find.byType(SnackBar), findsNothing);
    expect(find.text('Signed in as Alex'), findsOneWidget);
  });

  testWidgets('share_server_address_refusal_allows_retry', (tester) async {
    var attempts = 0;
    shareSheet(tester, (_) async {
      if (++attempts == 1) throw PlatformException(code: 'private detail');
      return '';
    });
    await pump(tester, phone.sessions(), (_, _) {});
    final button = find.byTooltip('Share server address');
    await tester.tap(button);
    await tester.pumpAndSettle();
    expect(
      find.text("Couldn't open the share sheet. Try again."),
      findsOneWidget,
    );
    expect(find.textContaining('private detail'), findsNothing);
    await tester.tap(button);
    await tester.pumpAndSettle();
    expect(attempts, 2);
    expect(
      find.text("Couldn't open the share sheet. Try again."),
      findsNothing,
    );
  });

  testWidgets('shows_account_and_server_without_ids', (tester) async {
    await pump(tester, phone.sessions(), (_, _) {});

    expect(find.text('Signed in as Alex'), findsOneWidget);
    expect(find.text('Home'), findsOneWidget);
    expect(find.text('home.example.org'), findsOneWidget);
    expect(find.textContaining(subject), findsNothing);
    expect(find.textContaining('household'), findsNothing);
  });

  testWidgets('rows_lie_in_three_groups_with_one_left_edge', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: SignedInPage(
          session: session,
          sessions: _Sessions(
            phone.accounts,
            const AccountSignedOut(revoked: true),
          ),
          onSignedOut: (_, _) {},
          you: [StubeValueTile(icon: 'key', title: 'Sessions', onTap: () {})],
          home: [StubeValueTile(icon: 'grid', title: 'Apps', onTap: () {})],
          app: [
            StubeValueTile(icon: 'language', title: 'Language', onTap: () {}),
          ],
        ),
      ),
    );

    for (final (group, row) in [
      ('You', 'Sessions'),
      ('This home', 'Apps'),
      ('Stube', 'Language'),
    ]) {
      expect(
        find.descendant(
          of: find.widgetWithText(StubeSettingsGroup, group),
          matching: find.text(row),
        ),
        findsOneWidget,
      );
      final icon = find.descendant(
        of: find.widgetWithText(StubeValueTile, row),
        matching: find.byType(StubeIcon),
      );
      expect(
        tester.getTopLeft(find.text(group)).dx,
        tester.getTopLeft(icon.first).dx,
      );
    }
    expect(
      find.ancestor(
        of: find.text('Sign out'),
        matching: find.byType(StubeSettingsGroup),
      ),
      findsNothing,
    );
  });

  testWidgets('sign_out_asks_first_and_cancel_changes_nothing', (tester) async {
    final sessions = _Sessions(
      phone.accounts,
      const AccountSignedOut(revoked: true),
    );
    var signedOut = false;
    await pump(tester, sessions, (_, _) => signedOut = true);

    await tester.tap(find.text('Sign out'));
    await tester.pumpAndSettle();
    expect(find.text('Sign out of home.example.org?'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();

    expect(sessions.signOuts, 0);
    expect(signedOut, isFalse);
    expect(find.text('Signed in as Alex'), findsOneWidget);
  });

  testWidgets('sign_out_returns_to_the_servers_sign_in', (tester) async {
    Server? returned;
    String? notice = 'unset';
    await pump(tester, phone.sessions(), (server, said) {
      returned = server;
      notice = said;
    });

    await tester.tap(find.text('Sign out'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await settle(tester, done: () => returned != null);

    expect(returned?.origin, Uri.parse(home));
    expect(notice, isNull);
    expect(phone.secrets.values, isEmpty, reason: 'the token is deleted');
    expect(
      phone.accountsFile.readAsStringSync(),
      isNot(contains(subject)),
      reason: 'the record is removed',
    );
  });

  testWidgets('signing_out_hides_household_switch_until_blocked', (
    tester,
  ) async {
    final gate = Completer<SignOutOutcome>();
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: SignedInPage(
          session: session,
          sessions: _Sessions(phone.accounts, gate.future),
          onSignedOut: (_, _) => fail('sign-out was blocked'),
          home: [TextButton(onPressed: () {}, child: const Text('Household'))],
        ),
      ),
    );
    final household = find.text('Household');
    expect(household.hitTestable(), findsOneWidget);
    await tester.tap(find.text('Sign out'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await tester.pumpAndSettle();
    expect(find.text('Signing out…'), findsOneWidget);
    expect(household, findsNothing);
    gate.complete(const AccountSignOutBlocked(SignOutBlock.accountLocked));
    await tester.pumpAndSettle();
    expect(household.hitTestable(), findsOneWidget);
  });

  testWidgets('a_blocked_sign_out_keeps_the_session_and_says_so', (
    tester,
  ) async {
    final sessions = _Sessions(
      phone.accounts,
      const AccountSignOutBlocked(SignOutBlock.accountLocked),
    );
    var signedOut = false;
    await pump(tester, sessions, (_, _) => signedOut = true);

    await tester.tap(find.text('Sign out'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await tester.pumpAndSettle();

    expect(signedOut, isFalse);
    expect(find.textContaining("You're still signed in"), findsOneWidget);
    expect(find.text('Sign out'), findsOneWidget, reason: 'can try again');
  });

  testWidgets('a_partial_sign_out_says_what_is_left', (tester) async {
    Future<void> signOutWith(SignOutLeftover leftover) async {
      final sessions = _Sessions(
        phone.accounts,
        AccountSignOutPartial(leftover),
      );
      String? notice;
      var signedOut = false;
      await pump(tester, sessions, (_, said) {
        signedOut = true;
        notice = said;
      });
      await tester.tap(find.text('Sign out'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
      await tester.pumpAndSettle();
      switch (leftover) {
        case SignOutLeftover.secret || SignOutLeftover.revokedSecret:
          expect(signedOut, isFalse, reason: 'the token may still be live');
          expect(find.textContaining("Couldn't remove"), findsOneWidget);
        case SignOutLeftover.record || SignOutLeftover.cache:
          expect(signedOut, isTrue);
          expect(notice, contains("couldn't be removed"));
      }
    }

    await signOutWith(SignOutLeftover.secret);
    await signOutWith(SignOutLeftover.cache);
  });
}
