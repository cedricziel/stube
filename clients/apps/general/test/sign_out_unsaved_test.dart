import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/signed_in_page.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/kept_text.dart';
import 'package:stube_module/module_web_view.dart' show HostPageAssets;
import 'package:stube_ui/stube_ui.dart';
import 'package:webview_flutter_platform_interface/webview_flutter_platform_interface.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/household_server.dart';
import 'support/webview_platform.dart';

/// Stands in for the script in the page, which has its own test in a browser.
class _Page {
  _Page() {
    platform.onCreate = (page) => page.onLoadHtml = (html) {
      final asked = RegExp(r'\)\((\{"account".*?\})\)\.then').firstMatch(html);
      if (asked == null) return;
      final request = jsonDecode(asked[1]!) as Map<String, Object?>;
      asks.add(request);
      if (silent) return;
      final forget = request['forget']! as bool;
      final failed = forget && !deletes;
      page.post(
        'StubeKept',
        failed
            ? 'null'
            : jsonEncode({
                'here': forget ? 0 : here,
                'elsewhere': forget ? 0 : elsewhere,
              }),
      );
    };
    WebViewPlatform.instance = platform;
  }

  final platform = HostWebViewPlatform();
  final asks = <Map<String, Object?>>[];
  int here = 0;
  int elsewhere = 0;
  bool deletes = true;
  bool silent = false;

  Iterable<Object?> get forgotten => [
    for (final ask in asks)
      if (ask['forget'] == true) ask['account'],
  ];
}

class _Sessions extends AccountSessions {
  _Sessions(Phone phone, this.outcome)
    : super(
        base: phone.accounts,
        secrets: FakeSecrets(),
        hooks: const AccountSignOutHooks.none(),
      );

  final SignOutOutcome outcome;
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
  late _Page page;

  setUp(() async {
    phone = await Phone.create();
    session = (await phone.seed())!;
    page = _Page();
  });

  tearDown(() => phone.dispose());

  Future<({_Sessions sessions, List<String?> notices, List<String> opened})>
  show(
    WidgetTester tester, {
    SignOutOutcome outcome = const AccountSignedOut(revoked: true),
    bool notes = true,
  }) async {
    final sessions = _Sessions(phone, outcome);
    final notices = <String?>[];
    final opened = <String>[];
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: SignedInPage(
          session: session,
          sessions: sessions,
          kept: KeptText(session.server.origin),
          onOpenNotes: notes ? () => opened.add('notes') : null,
          onSignedOut: (_, notice) => notices.add(notice),
        ),
      ),
    );
    await tester.tap(find.text('Sign out'));
    await tester.pumpAndSettle();
    return (sessions: sessions, notices: notices, opened: opened);
  }

  Finder inDialog(String text) =>
      find.descendant(of: find.byType(AlertDialog), matching: find.text(text));

  testWidgets('signing_out_asks_and_deletes', (tester) async {
    page
      ..here = 2
      ..elsewhere = 1;
    final app = await show(tester);
    expect(find.textContaining('Text in 3 notes is only'), findsOneWidget);
    expect(find.textContaining('1 note is in another'), findsOneWidget);
    expect(page.forgotten, isEmpty);

    await tester.tap(inDialog('Sign out and delete'));
    await tester.pumpAndSettle();
    expect(app.sessions.signOuts, 1);
    expect(page.forgotten, [session.record.accountId]);
    expect(app.notices, [null]);
  });

  testWidgets('it_asks_at_the_address_of_the_server', (tester) async {
    await show(tester);
    final loaded = page.platform.asking.last.pages.first;
    expect(loaded.baseUrl, '${session.server.origin}/');
    expect(loaded.html, contains("default-src 'none'"));
    expect(page.asks.single, {
      'account': session.record.accountId,
      'household': session.tokens.household,
      'forget': false,
    });
    // Nothing of it stays open.
    expect(page.platform.asking.last.pages.last.baseUrl, isNull);
  });

  testWidgets('without_unsaved_text_the_question_is_as_before', (tester) async {
    final app = await show(tester);
    expect(find.textContaining('only on this device'), findsNothing);
    await tester.tap(inDialog('Sign out'));
    await tester.pumpAndSettle();
    expect(app.sessions.signOuts, 1);
    expect(page.forgotten, isEmpty);
  });

  testWidgets('cancel_has_the_focus_and_changes_nothing', (tester) async {
    page.here = 1;
    final app = await show(tester);
    expect(
      Focus.of(tester.element(inDialog('Cancel'))).hasPrimaryFocus,
      isTrue,
    );
    await tester.tap(inDialog('Cancel'));
    await tester.pumpAndSettle();
    expect(app.sessions.signOuts, 0);
    expect(page.forgotten, isEmpty);
  });

  testWidgets('save_first_opens_notes', (tester) async {
    page.here = 1;
    final app = await show(tester);
    await tester.tap(inDialog('Save first'));
    await tester.pumpAndSettle();
    expect(app.opened, ['notes']);
    expect(app.sessions.signOuts, 0);
    expect(page.forgotten, isEmpty);
  });

  testWidgets('it_offers_no_save_that_cannot_work', (tester) async {
    page.elsewhere = 1;
    await show(tester);
    expect(inDialog('Sign out and delete'), findsOneWidget);
    expect(inDialog('Save first'), findsNothing);
    await tester.tap(inDialog('Cancel'));
    await tester.pumpAndSettle();

    page.here = 1;
    await show(tester, notes: false);
    expect(inDialog('Save first'), findsNothing);
  });

  testWidgets('a_sign_out_that_fails_keeps_the_text', (tester) async {
    page.here = 1;
    final app = await show(
      tester,
      outcome: const AccountSignOutBlocked(SignOutBlock.accountLocked),
    );
    await tester.tap(inDialog('Sign out and delete'));
    await tester.pumpAndSettle();
    expect(app.sessions.signOuts, 1);
    expect(page.forgotten, isEmpty);
    expect(app.notices, isEmpty);
  });

  testWidgets('text_that_could_not_be_deleted_is_not_passed_over', (
    tester,
  ) async {
    page
      ..here = 1
      ..deletes = false;
    final app = await show(tester);
    await tester.tap(inDialog('Sign out and delete'));
    await tester.pumpAndSettle();
    expect(app.notices.single, contains("couldn't be deleted"));
  });

  testWidgets('storage_that_hangs_does_not_hold_up_a_sign_out', (tester) async {
    page.silent = true;
    final app = await show(tester);
    expect(find.byType(AlertDialog), findsNothing);
    await tester.pump(const Duration(seconds: 5));
    await tester.pumpAndSettle();
    await tester.tap(inDialog('Sign out'));
    await tester.pumpAndSettle();
    expect(app.sessions.signOuts, 1);
  });

  group('in the shell', () {
    late HouseholdServer server;
    late AccountSessions sessions;
    final signedOut = <String?>[];

    Future<void> open(WidgetTester tester, List<String> apps) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      signedOut.clear();
      server.modules[homeId] = [for (final id in apps) navModule(id, id)];
      const folder = '../../packages/stube_module/assets/host';
      final assets = HostPageAssets(
        template: File('$folder/host.html').readAsStringSync(),
        bridge: File('$folder/host.js').readAsStringSync(),
      );
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: ModuleShell(
            session: session,
            sessions: sessions,
            httpClient: server.client,
            webSession: WebSessionCleanup(FakeCookieStore()),
            loadHostPage: () async => assets,
            onSignInAgain: () {},
            onSignedOut: (_, notice) => signedOut.add(notice),
          ),
        ),
      );
      await settleOrFail(
        tester,
        done: () => find.byType(NavigationBar).evaluate().isNotEmpty,
        what: 'the signed-in shell',
      );
      await tester.tap(find.text('Settings').last);
      await settleOrFail(
        tester,
        done: () => find.text('Household').evaluate().isNotEmpty,
        what: 'Settings',
      );
    }

    setUp(() async {
      server = HouseholdServer();
      final signedIn = await signInTo(phone, server.client);
      session = signedIn.session;
      sessions = signedIn.sessions;
      page.here = 1;
    });

    testWidgets('save_first_shows_notes_and_keeps_the_text', (tester) async {
      await open(tester, ['files', 'notes']);
      await tester.ensureVisible(find.text('Sign out'));
      await tester.tap(find.text('Sign out'));
      await settleOrFail(
        tester,
        done: () => inDialog('Save first').evaluate().isNotEmpty,
        what: 'the question',
      );
      await tester.tap(inDialog('Save first'));
      await settleOrFail(
        tester,
        done: () => page.platform.controllers.isNotEmpty,
        what: 'the page of Notes',
      );
      expect(signedOut, isEmpty);
      expect(page.forgotten, isEmpty);
    });

    testWidgets('an_expired_session_keeps_the_text', (tester) async {
      await open(tester, ['notes']);
      server.exchangeRefusal = (status: 400, error: 'invalid_grant');
      await tester.tap(find.text('Household'));
      await settleOrFail(
        tester,
        done: () => find.text('Cabin').evaluate().isNotEmpty,
        what: 'the households',
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Cabin'));
      await settleOrFail(
        tester,
        done: () => signedOut.isNotEmpty,
        what: 'the end of the session',
      );
      expect(page.asks, isEmpty);
    });
  });
}
