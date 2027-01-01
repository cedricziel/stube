import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/texts/hub_texts.dart';
import 'package:general/watch_direct.dart';
import 'package:general/watch_direct_page.dart';
import 'package:general/watch_shopping.dart' show watchChannel;
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import '../../../packages/stube_ui/test/support/large_text.dart';
import 'support/bundled_font.dart';
import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/german_screen.dart';
import 'support/home.dart';
import 'support/household_server.dart';

final _iphone = TargetPlatformVariant.only(TargetPlatform.iOS);

/// The iPhone's side of a paired Watch.
class _Watch {
  Map<String, Object?>? signIn;
  bool paired = true;
  bool reachable = true;

  /// What the Watch says about a code.
  String says = 'on';

  /// Whether it goes out of reach once it has the code.
  bool leaves = false;
  final calls = <MethodCall>[];

  Future<Object?> answer(MethodCall call) async {
    calls.add(call);
    switch (call.method) {
      case 'directState':
        return {
          'status': !paired
              ? 'unavailable'
              : signIn == null
              ? 'off'
              : 'on',
          'reachable': reachable,
          'household': signIn?['household'],
          'account': signIn?['account'],
        };
      case 'directOn':
        if (says != 'on' && says != 'silent' && says != 'unanswered') {
          return says;
        }
        signIn = (call.arguments as Map).cast<String, Object?>();
        if (leaves) reachable = false;
        return says == 'silent' ? Completer<Object?>().future : says;
      case 'directOff':
        if (!reachable) return 'unreachable';
        signIn = null;
        return 'off';
    }
    return null;
  }

  List<String> get changes => [
    for (final call in calls)
      if (const {'directOn', 'directOff'}.contains(call.method)) call.method,
  ];
}

/// **Use the Watch without iPhone**, from the settings row through the real shell with a synthetic
/// server and Watch.
void main() {
  late Phone phone;
  late HouseholdServer server;
  late AccountSession session;
  late AccountSessions sessions;
  late _Watch watch;

  setUpAll(loadBundledFont);

  setUp(() async {
    phone = await Phone.create();
    server = HouseholdServer();
    server.modules[homeId] = [navModule('tasks', 'Tasks')];
    final signedIn = await signInTo(phone, server.client);
    session = signedIn.session;
    sessions = signedIn.sessions;
    watch = _Watch();
  });

  tearDown(() => phone.dispose());

  void bridge(WidgetTester tester) {
    final messenger = tester.binding.defaultBinaryMessenger
      ..setMockMethodCallHandler(watchChannel, watch.answer);
    addTearDown(() => messenger.setMockMethodCallHandler(watchChannel, null));
  }

  Map<String, Object?> signInOf(String household) => {
    'household': household,
    'account': session.record.accountId,
  };

  Future<void> openSettings(WidgetTester tester) async {
    bridge(tester);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (context, child) =>
            StubeLanguageScope(language: StubeLanguage.english, child: child!),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: server.client,
          webSession: WebSessionCleanup(FakeCookieStore()),
          onSignInAgain: () {},
          onSignedOut: (_, _) {},
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () => find.byType(StubeScaffold).evaluate().isNotEmpty,
      what: 'the signed-in shell',
    );
    await chooseSettings(tester);
    await tester.pumpAndSettle();
  }

  Future<void> tap(WidgetTester tester, String label) async {
    await tester.ensureVisible(find.text(label));
    await tester.pumpAndSettle();
    await tester.tap(find.text(label));
    await tester.pumpAndSettle();
  }

  const setting = 'Use the Watch without iPhone';

  testWidgets('hands_the_code_to_the_watch', (tester) async {
    await openSettings(tester);
    expect(find.text('Off'), findsOneWidget);
    await tap(tester, setting);
    await tap(tester, 'Turn on');

    expect(find.textContaining('Your Watch is connected'), findsOneWidget);
    expect(server.watchCodes, [homeId]);
    final sent = watch.calls.singleWhere((c) => c.method == 'directOn');
    expect(sent.arguments, {
      'code': 'watch-code-1',
      'server': 'https://public.example.org',
      'name': 'Flat',
      ...signInOf(homeId),
    });
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.text('Connected'), findsOneWidget);

    await tap(tester, setting);
    await tap(tester, 'Turn off');
    expect(watch.signIn, isNull);
    expect(find.text('Turn on'), findsOneWidget);
  }, variant: _iphone);

  testWidgets('never_sends_its_own_tokens', (tester) async {
    await openSettings(tester);
    await tap(tester, setting);
    await tap(tester, 'Turn on');
    await tap(tester, 'Turn off');

    final said = [for (final call in watch.calls) '${call.arguments}'].join();
    expect(said, contains('watch-code-1'));
    expect(said, isNot(contains(accessFor(homeId))));
    expect(said, isNot(contains('refresh')));
  }, variant: _iphone);

  testWidgets('says_what_is_missing', (tester) async {
    await openSettings(tester);
    await tap(tester, setting);

    watch.reachable = false;
    await tap(tester, 'Turn on');
    expect(find.textContaining('cannot reach the Watch'), findsOneWidget);
    expect(server.watchCodes, isEmpty);

    watch.reachable = true;
    server.watchStatus = 404;
    await tap(tester, 'Turn on');
    expect(find.textContaining('server needs an update'), findsOneWidget);
    expect(watch.changes, isEmpty);

    server.watchStatus = null;
    for (final (says, words) in [
      ('address', 'public address'),
      ('unreachable', 'cannot reach the Watch'),
      ('refused', 'did not allow it'),
    ]) {
      watch.says = says;
      await tap(tester, 'Turn on');
      expect(find.textContaining(words), findsOneWidget);
    }

    watch.says = 'on';
    server.holdWatch = Completer();
    await tester.tap(find.text('Turn on'));
    await tester.pump();
    expect(find.text('Connecting'), findsOneWidget);
    server.holdWatch!.complete();
    await tester.pumpAndSettle();
    expect(find.textContaining('Your Watch is connected'), findsOneWidget);

    watch.reachable = false;
    await tap(tester, 'Turn off');
    expect(find.textContaining('To end its access now'), findsOneWidget);
    expect(find.text('Turn off'), findsOneWidget);
  }, variant: _iphone);

  for (final silence in ['silent', 'unanswered']) {
    testWidgets('not_called_off_when_$silence', (tester) async {
      await openSettings(tester);
      await tap(tester, setting);
      watch
        ..says = silence
        ..leaves = true;
      await tester.tap(find.text('Turn on'));
      await tester.pump(const Duration(seconds: 46));
      await tester.pumpAndSettle();
      expect(watch.signIn, isNotNull);
      expect(watch.changes, ['directOn', 'directOff']);
      expect(find.textContaining('To end its access now'), findsOneWidget);
      expect(find.text('Turn off'), findsOneWidget);

      watch.reachable = true;
      await tap(tester, 'Turn off');
      watch.leaves = false;
      await tester.tap(find.text('Turn on'));
      await tester.pump(const Duration(seconds: 46));
      await tester.pumpAndSettle();
      expect(watch.signIn, isNull);
      expect(find.textContaining('cannot reach the Watch'), findsOneWidget);
      expect(find.text('Turn on'), findsOneWidget);
    }, variant: _iphone);
  }

  testWidgets('another_account_or_household_ends_it', (tester) async {
    watch.signIn = signInOf(cabinId);
    await openSettings(tester);
    expect(watch.changes, ['directOff']);
    expect(find.text('Off'), findsOneWidget);
  }, variant: _iphone);

  testWidgets('without_a_watch_nothing_is_offered', (tester) async {
    watch.paired = false;
    await openSettings(tester);
    expect(find.text(setting), findsNothing);
  }, variant: _iphone);

  for (final language in StubeLanguage.values) {
    testWidgets('reads_well_large_in_${language.name}', (tester) async {
      useLargeTextPhone(tester);
      bridge(tester);
      final direct = WatchDirect(
        household: homeId,
        account: session.record.accountId,
        api: () => throw StateError('refused'),
        isCurrent: () => true,
      );
      addTearDown(direct.dispose);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: StubeLanguageScope(
            language: language,
            child: WatchDirectPage(watch: direct),
          ),
        ),
      );
      Future<void> check() async {
        await tester.pumpAndSettle();
        expectReadable(tester);
        if (language.locale.languageCode == 'de') {
          expectGerman(tester, formal: language == StubeLanguage.germanFormal);
        }
      }

      await direct.read();
      await check();
      await direct.turnOn();
      expect(direct.failure, WatchDirectFailure.refused);
      await check();
      watch.reachable = false;
      await direct.turnOn();
      expect(direct.failure, WatchDirectFailure.watch);
      await check();
      watch.signIn = signInOf(homeId);
      await direct.read();
      await check();
      await direct.turnOff();
      expect(direct.failure, WatchDirectFailure.later);
      await check();
    }, variant: _iphone);

    testWidgets('failures_read_well_large_in_${language.name}', (tester) async {
      useLargeTextPhone(tester);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: StubeLanguageScope(
            language: language,
            child: Builder(
              builder: (context) => Scaffold(
                body: ListView(
                  children: [
                    for (final failure in WatchDirectFailure.values)
                      StubeMessageBlock.error(
                        message: HubTexts.of(context).devices
                            .watchDirectFailed(failure),
                      ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      expectReadable(tester);
    }, variant: _iphone);
  }
}
