// Settings' list of sign-ins stays while it cannot be read again.

import 'package:flutter_test/flutter_test.dart';
import 'package:general/sessions_page.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/fixture.dart';
import 'support/household_server.dart';

void main() {
  late Phone phone;
  late HouseholdServer server;
  late AccountSession session;

  setUp(() async {
    phone = await Phone.create();
    server = HouseholdServer();
    session = (await signInTo(phone, server.client)).session;
  });

  tearDown(() => phone.dispose());

  const old = 'Couldn’t refresh. This may be out of date.';

  Future<void> open(WidgetTester tester) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: SessionsPage(
          client: MySessionsClient(
            session: session,
            httpClient: server.client,
            isCurrent: () => true,
            onAuthenticationFailure: (_) async {},
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.tap(finder);
    await tester.pumpAndSettle();
  }

  final end = find.widgetWithText(TextButton, 'Sign out');

  for (final status in [500, 401]) {
    testWidgets('a_reload_answered_$status keeps_the_list_and_ends_nothing', (
      tester,
    ) async {
      await open(tester);
      expect(end, findsOneWidget);
      server.listSessionsStatus = status;
      // A refused read asks for a new token first, which takes real time.
      await tester.tap(find.text('Reload'));
      await settle(tester, done: () => find.text(old).evaluate().isNotEmpty);

      expect(find.text(old), findsOneWidget);
      expect(tester.widget<TextButton>(end).onPressed, isNull);

      server.listSessionsStatus = null;
      await tap(tester, find.text('Retry'));
      expect(find.text(old), findsNothing);
      expect(tester.widget<TextButton>(end).onPressed, isNotNull);
    });
  }

  for (final status in [403, 404]) {
    testWidgets('a_reload_answered_$status removes_the_list', (tester) async {
      await open(tester);
      server.listSessionsStatus = status;
      await tap(tester, find.text('Reload'));

      expect(end, findsNothing);
      expect(find.text(old), findsNothing);
    });
  }

  testWidgets('an_ended_session_does_not_stay_when_the_list_cannot_be_read', (
    tester,
  ) async {
    await open(tester);
    await tap(tester, end);
    server.listSessionsStatus = 500;
    await tap(tester, find.widgetWithText(FilledButton, 'Confirm sign out'));

    expect(end, findsNothing);
    expect(find.text(old), findsOneWidget);
    expect(find.textContaining('This device'), findsOneWidget);
  });
}
