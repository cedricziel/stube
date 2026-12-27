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

  setUp(() async {
    phone = await Phone.create();
    server = HouseholdServer();
    session = (await signInTo(phone, server.client)).session;
    current = true;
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
            onAuthenticationFailure: (_) async {},
          ),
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
    expect(find.textContaining('Nothing is deleted'), findsOneWidget);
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
