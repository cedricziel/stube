import 'package:flutter_test/flutter_test.dart';
import 'package:general/household_members_page.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/fixture.dart';
import 'support/household_server.dart';

const sam = 'stube:core:account:sam';

void main() {
  late Phone phone;
  late HouseholdServer server;
  late AccountSession session;
  var current = true;
  var left = 0;
  var sessionEnded = 0;

  setUp(() async {
    phone = await Phone.create();
    server = HouseholdServer();
    session = (await signInTo(phone, server.client)).session;
    current = true;
    left = 0;
    sessionEnded = 0;
    server.roster
      ..add(rosterMember(sam, 'sam', 'Sam Reed', 'member'))
      ..add(rosterMember('stube:core:account:kim', 'kim', 'Kim Ash', 'owner'));
  });

  tearDown(() => phone.dispose());

  Future<void> open(WidgetTester tester, {double textScale = 1}) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(textScale)),
          child: child!,
        ),
        home: HouseholdMembersPage(
          household: MyHousehold(
            id: homeId,
            name: 'Flat',
            role: 'admin',
            current: true,
          ),
          client: HouseholdMembersClient(
            session: session,
            httpClient: server.client,
            isCurrent: () => current,
            onAuthenticationFailure: (_) async => sessionEnded++,
          ),
          onLeft: () async => left++,
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  Finder remove(String name) => find.bySemanticsLabel('Remove $name');

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.ensureVisible(finder);
    await tester.tap(finder);
    await tester.pumpAndSettle();
  }

  Future<void> confirm(WidgetTester tester) =>
      tap(tester, find.text('Remove member'));

  testWidgets('remove_member_after_confirmation_rereads_the_list', (
    tester,
  ) async {
    await open(tester);
    await tap(tester, remove('Sam Reed'));
    expect(find.text('Remove Sam Reed from Flat?'), findsOneWidget);
    expect(
      find.textContaining('app passwords and access tokens for it are deleted'),
      findsOneWidget,
    );
    expect(
      find.textContaining(
        'Unless they join again, their private calendar, any calendars that '
        'only they can see, their private contacts and their private task '
        'list are deleted after 30 days. Any calendars that they share stay '
        'for the people who can see them.',
      ),
      findsOneWidget,
    );
    await tap(tester, find.text('Cancel'));
    expect(server.removals, isEmpty);
    await tap(tester, remove('Sam Reed'));
    await confirm(tester);
    expect(server.removals, [sam]);
    expect(find.text('Sam Reed was removed from Flat.'), findsOneWidget);
    expect(find.text('Sam Reed'), findsNothing);
    expect(find.text('Kim Ash'), findsOneWidget);
  });

  testWidgets('remove_is_offered_only_where_the_server_allows_it', (
    tester,
  ) async {
    await open(tester);
    expect(find.text('@alex · Household admin (you)'), findsOneWidget);
    expect(remove('Sam Reed'), findsOneWidget);
    expect(remove('Alex Lake'), findsNothing);
    expect(remove('Kim Ash'), findsNothing);
    server.roster.first['role'] = 'owner';
    await tap(tester, find.text('Reload'));
    expect(remove('Kim Ash'), findsOneWidget);
    server.roster.first['role'] = 'member';
    await tap(tester, find.text('Reload'));
    expect(remove('Sam Reed'), findsNothing);
  });

  testWidgets('remove_denied_says_so_and_rereads', (tester) async {
    server.removeStatus = 403;
    await open(tester);
    await tap(tester, remove('Sam Reed'));
    await confirm(tester);
    expect(find.textContaining('Access denied'), findsWidgets);
    expect(find.text('Sam Reed'), findsOneWidget);
    expect(find.text('Remove member'), findsNothing);
  });

  testWidgets('remove_stops_when_the_role_changed_meanwhile', (tester) async {
    await open(tester);
    await tap(tester, remove('Sam Reed'));
    server.roster[1]['role'] = 'guest';
    await confirm(tester);
    expect(server.removals, isEmpty);
    expect(find.textContaining("Sam Reed's role changed"), findsOneWidget);
    expect(find.text('@sam · Guest'), findsOneWidget);
    expect(find.text('Remove member'), findsNothing);
  });

  testWidgets('remove_stops_when_own_role_was_taken_away', (tester) async {
    await open(tester);
    await tap(tester, remove('Sam Reed'));
    server.roster.first['role'] = 'member';
    await confirm(tester);
    expect(server.removals, isEmpty);
    expect(find.textContaining('Access denied'), findsWidgets);
    expect(remove('Sam Reed'), findsNothing);
  });

  testWidgets('lost_reply_retry_claims_only_what_the_list_shows', (
    tester,
  ) async {
    server.lostRemoves = 2;
    await open(tester);
    await tap(tester, remove('Sam Reed'));
    await confirm(tester);
    expect(find.textContaining('No confirmation received'), findsOneWidget);
    expect(find.textContaining('was removed'), findsNothing);
    server.removals.clear();
    await tap(tester, find.text('Retry removal'));
    expect(server.removals, isEmpty);
    expect(
      find.text('Sam Reed is no longer a member of Flat.'),
      findsOneWidget,
    );
    expect(find.textContaining('was removed'), findsNothing);
  });

  testWidgets('household_change_stops_the_removal', (tester) async {
    await open(tester);
    await tap(tester, remove('Sam Reed'));
    current = false;
    await confirm(tester);
    expect(server.removals, isEmpty);
    expect(find.textContaining('was removed'), findsNothing);
  });

  Finder leave() => find.widgetWithText(TextButton, 'Leave household');

  Future<void> confirmLeave(WidgetTester tester) =>
      tap(tester, find.widgetWithText(FilledButton, 'Leave household'));

  testWidgets('leave_after_confirmation_says_the_household_was_left', (
    tester,
  ) async {
    await open(tester);
    await tap(tester, leave());
    expect(find.text('Leave Flat?'), findsOneWidget);
    expect(find.textContaining('signs you out'), findsOneWidget);
    expect(
      find.textContaining(
        'Unless you join again, your private calendar, calendars that only '
        'you can see, your private contacts and your private task list are '
        'deleted after 30 days. Calendars that you share stay for the people '
        'who can see them.',
      ),
      findsOneWidget,
    );
    await tap(tester, find.text('Cancel'));
    expect(server.removals, isEmpty);
    await tap(tester, leave());
    await confirmLeave(tester);
    expect(server.removals, [subject]);
    expect(left, 1);
    expect(
      find.text('You left Flat. Sign in again to continue.'),
      findsOneWidget,
    );
    expect(find.text('Reload'), findsNothing);
    expect(find.text('Sam Reed'), findsNothing);
  });

  testWidgets('only_owner_is_told_why_they_cannot_leave', (tester) async {
    server.roster.first['role'] = 'owner';
    server.roster.removeWhere((member) => member['username'] == 'kim');
    await open(tester);
    expect(leave(), findsNothing);
    expect(find.textContaining('only owner of Flat'), findsOneWidget);
  });

  testWidgets('last_owner_refusal_is_explained', (tester) async {
    server.roster.first['role'] = 'owner';
    server.removeStatus = 409;
    await open(tester);
    await tap(tester, leave());
    await confirmLeave(tester);
    expect(find.textContaining('only owner of Flat'), findsOneWidget);
    expect(left, 0);
    expect(find.text('Sam Reed'), findsOneWidget);
  });

  testWidgets('leave_stops_when_the_other_owner_left_meanwhile', (
    tester,
  ) async {
    server.roster.first['role'] = 'owner';
    await open(tester);
    await tap(tester, leave());
    server.roster.removeWhere((member) => member['username'] == 'kim');
    await confirmLeave(tester);
    expect(server.removals, isEmpty);
    expect(find.textContaining('only owner of Flat'), findsWidgets);
  });

  testWidgets('lost_reply_when_leaving_never_claims_it_left', (tester) async {
    server.lostRemoves = 1;
    await open(tester);
    await tap(tester, leave());
    // The retried request finds the sign-in ended; the token refresh needs real time.
    final confirm = find.widgetWithText(FilledButton, 'Leave household');
    await tester.ensureVisible(confirm);
    await tester.tap(confirm);
    await settle(tester, done: () => sessionEnded > 0);
    expect(sessionEnded, 1);
    expect(left, 0);
    expect(find.textContaining('You left'), findsNothing);
  });

  testWidgets('household_change_stops_leaving', (tester) async {
    await open(tester);
    await tap(tester, leave());
    current = false;
    await confirmLeave(tester);
    expect(server.removals, isEmpty);
    expect(left, 0);
  });

  testWidgets('remove_member_works_with_large_text_and_a_screen_reader', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await open(tester, textScale: 2);
    await tap(tester, remove('Sam Reed'));
    expect(tester.takeException(), isNull);
    await expectLater(tester, meetsGuideline(androidTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    semantics.dispose();
  });
}
