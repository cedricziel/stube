import 'dart:async';
import 'dart:ui' show Tristate;

import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey, MethodChannel;
import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/signed_in_page.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/german_screen.dart';
import 'support/home.dart';
import 'support/household_server.dart';

void main() {
  late Phone phone;
  late HouseholdServer server;
  late AccountSession session;
  late AccountSessions sessions;
  var signInAgain = 0;
  final signedOut = <String?>[];

  setUp(() async {
    phone = await Phone.create();
    server = HouseholdServer();
    final signedIn = await signInTo(phone, server.client);
    session = signedIn.session;
    sessions = signedIn.sessions;
    signInAgain = 0;
    signedOut.clear();
  });

  tearDown(() => phone.dispose());

  Future<void> open(
    WidgetTester tester, {
    double textScale = 1,
    StubeLanguage language = StubeLanguage.english,
  }) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(textScale)),
          child: StubeLanguageScope(language: language, child: child!),
        ),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: server.client,
          webSession: WebSessionCleanup(FakeCookieStore()),
          onSignInAgain: () => signInAgain++,
          onSignedOut: (_, notice) => signedOut.add(notice),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await leaveHome(tester);
  }

  Finder inBar(String label) => find.descendant(
    of: find.byType(NavigationBar),
    matching: find.text(label),
  );

  List<String> barLabels(WidgetTester tester) => tester
      .widgetList<NavigationDestination>(find.byType(NavigationDestination))
      .map((d) => d.label)
      .skipWhile((label) => label == 'Home')
      .toList();

  Future<void> openSettings(WidgetTester tester) async {
    await chooseSettings(tester);
    await settle(
      tester,
      done: () => find.text('Household').evaluate().isNotEmpty,
    );
    await tester.pumpAndSettle();
  }

  Future<void> openChooser(WidgetTester tester) async {
    await tester.ensureVisible(find.text('Household'));
    await tester.tap(find.text('Household'));
    await tester.pumpAndSettle();
  }

  Future<void> choose(WidgetTester tester, String name) async {
    await tester.tap(
      find.descendant(of: find.byType(StubeSheet), matching: find.text(name)),
    );
    await tester.pump();
  }

  Finder row(String name) =>
      find.descendant(of: find.byType(StubeSheet), matching: find.text(name));

  Future<void> openRoster(WidgetTester tester) async {
    await open(tester);
    await openSettings(tester);
    final tile = find.text('Household members');
    await tester.ensureVisible(tile);
    await tester.tap(tile);
    await tester.pumpAndSettle();
  }

  testWidgets('the account page and Home are in German', (tester) async {
    server.modules[homeId] = [
      navModule('files', 'Files', icon: 'folder'),
      navModule('photos', 'Photos', icon: 'photos'),
    ];
    await open(tester, language: StubeLanguage.german);
    await chooseSettings(tester);
    await settle(
      tester,
      done: () => find.text('Haushalt').evaluate().isNotEmpty,
    );
    await tester.pumpAndSettle();

    final said = [
      for (final text in tester.widgetList<Text>(
        find.descendant(
          of: find.byType(SignedInPage),
          matching: find.byType(Text),
        ),
      ))
        text.data,
    ];
    printOnFailure(said.join('\n'));
    expect(
      said,
      containsAllInOrder([
        'Du',
        startsWith('Angemeldet als '),
        'Sitzungen und Geräte',
        'Anmeldungen prüfen oder ein anderes Gerät abmelden',
        'Dieses Zuhause',
        'Haushalt',
        'Flat',
        'Mitglieder des Haushalts',
        'Personen und Rollen',
        'Apps',
        '2 eingeschaltet',
        'Link öffnen',
        'Stube',
        'Sprache',
        'Lizenzen',
        'Open-Source-Software und Schriften',
        'Abmelden',
      ]),
    );
    expect(find.byTooltip('Serveradresse kopieren'), findsOneWidget);
    expect(find.byTooltip('Serveradresse teilen'), findsOneWidget);
    expect(find.byTooltip('Haushalte neu laden'), findsOneWidget);

    await tester.tap(find.text('Haushalt'));
    await tester.pumpAndSettle();
    expect(find.text('Haushalt wechseln'), findsOneWidget);
    server.exchangeRefusal = (status: 503, error: 'temporarily_unavailable');
    await choose(tester, 'Cabin');
    await settle(
      tester,
      done: () => find.text('Noch einmal versuchen').evaluate().isNotEmpty,
    );
    await tester.pumpAndSettle();
    expect(
      find.text(
        'Der Wechsel zu „Cabin“ hat nicht funktioniert. Du bist weiter in „Flat“.',
      ),
      findsOneWidget,
    );

    tester.widget<StubeScaffold>(find.byType(StubeScaffold)).onSelected(0);
    await tester.pumpAndSettle();
    expect(find.byTooltip('Haushalt wechseln'), findsOneWidget);
  });

  testWidgets('roster_reload_is_single_flight', (tester) async {
    await openRoster(tester);
    final gate = server.holdRoster = Completer<void>();
    final reload = tester
        .widget<TextButton>(find.widgetWithText(TextButton, 'Reload'))
        .onPressed!;
    reload();
    reload();
    await tester.pump();
    expect(find.text('Alex Lake'), findsOneWidget);
    server.rosterStatus = 403;
    gate.complete();
    await tester.pumpAndSettle();
    expect(
      server.requests.where((r) => r.path.endsWith('/members')),
      hasLength(2),
    );
    expect(find.text('Alex Lake'), findsNothing);
    expect(find.textContaining('Access denied'), findsOneWidget);
  });

  testWidgets('household_roster_clears_on_denial', (tester) async {
    await openRoster(tester);
    expect(find.text('Flat'), findsOneWidget);
    expect(find.text('Alex Lake'), findsOneWidget);
    expect(find.text('@alex · Household admin (you)'), findsOneWidget);
    expect(find.textContaining('hidden@example.test'), findsNothing);
    expect(find.text('Invite a member'), findsNothing);
    expect(server.handoffs, isEmpty);
    server.rosterStatus = 403;
    await tester.tap(find.text('Reload'));
    await tester.pumpAndSettle();
    expect(find.text('Alex Lake'), findsNothing);
    expect(find.textContaining('Access denied'), findsOneWidget);
  });

  testWidgets('leaving_the_open_household_signs_out_and_says_why', (
    tester,
  ) async {
    await openRoster(tester);
    await tester.tap(find.widgetWithText(TextButton, 'Leave household'));
    await tester.pumpAndSettle();
    final confirm = find.widgetWithText(FilledButton, 'Leave household');
    await tester.ensureVisible(confirm);
    await tester.tap(confirm);
    await settle(tester, done: () => signedOut.isNotEmpty);
    await tester.pumpAndSettle();
    expect(server.removals, [subject]);
    expect(signedOut, ['You left Flat. Sign in again to continue.']);
  });

  Future<void> createInvite(WidgetTester tester) async {
    await tester.tap(find.text('Invite a member'));
    await tester.pumpAndSettle();
    expect(find.text('Invite a member to Flat?'), findsOneWidget);
    await tester.tap(find.text('Create invitation'));
    await tester.pumpAndSettle();
  }

  testWidgets('invite_member_retries_and_shares', (tester) async {
    server.householdRole = 'admin';
    server.lostInvites = 2;
    final shares = <Object?>[];
    const channel = MethodChannel('dev.fluttercommunity.plus/share');
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(channel, (call) async {
      shares.add((call.arguments as Map<Object?, Object?>)['text']);
      return '';
    });
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    await openRoster(tester);
    await tester.tap(find.text('Invite a member'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(server.inviteKeys, isEmpty);
    await createInvite(tester);
    await tester.tap(find.text('Retry invitation'));
    await tester.pumpAndSettle();
    expect(server.inviteKeys, hasLength(3));
    expect(server.inviteKeys.first, isNotNull);
    expect(server.inviteKeys.toSet(), hasLength(1));
    expect(shares, isEmpty);
    expect(find.textContaining('test-link'), findsNothing);
    await tester.tap(find.byTooltip('Share invitation address'));
    await tester.pumpAndSettle();
    expect(shares, [server.inviteUrl]);
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    expect(find.byTooltip('Share invitation address'), findsNothing);
  });

  test('invite_expired_during_post_stops_automatic_retry', () async {
    var now = DateTime.utc(2026, 12, 1);
    final client = HouseholdMembersClient(
      session: session,
      httpClient: server.client,
      isCurrent: () => true,
      onAuthenticationFailure: (_) async {},
    );
    final attempt = client.inviteMember(now: () => now);
    server.lostInvites = 1;
    server.onInvite = () => now = now.add(const Duration(hours: 24));
    await expectLater(attempt.create(), throwsA(isA<TimeoutException>()));
    expect(server.inviteKeys, hasLength(1));
  });

  test('invite_expired_attempt_cannot_post_again', () async {
    var now = DateTime.utc(2026, 12, 1);
    final client = HouseholdMembersClient(
      session: session,
      httpClient: server.client,
      isCurrent: () => true,
      onAuthenticationFailure: (_) async {},
    );
    final attempt = client.inviteMember(now: () => now);
    server.lostInvites = 2;
    await expectLater(attempt.create(), throwsException);
    now = now.add(const Duration(hours: 24));
    await expectLater(attempt.create(), throwsA(isA<TimeoutException>()));
    expect(server.inviteKeys, hasLength(2));
  });

  testWidgets('invite_denied', (tester) async {
    server.householdRole = 'owner';
    server.inviteStatus = 403;
    await openRoster(tester);
    await createInvite(tester);
    expect(find.textContaining('Access denied'), findsOneWidget);
    expect(find.byTooltip('Share invitation address'), findsNothing);
  });

  testWidgets('invite_wrong_origin', (tester) async {
    server.householdRole = 'admin';
    server.inviteUrl = 'https://other.example.org/invite/test-link';
    await openRoster(tester);
    await createInvite(tester);
    expect(find.textContaining('Could not verify'), findsOneWidget);
    expect(find.byTooltip('Share invitation address'), findsNothing);
  });

  void pend(String id, {String role = 'member'}) =>
      server.pendingInvites[id] = {
        'id': id,
        'role': role,
        'expires_at': '2027-01-03T12:00:00Z',
        'max_uses': 1,
        'uses': 0,
        'created_at': '2026-12-27T12:00:00Z',
        'url': '$home/invite/secret-link',
      };

  Future<void> tapText(WidgetTester tester, String label) async {
    await tester.ensureVisible(find.text(label).first);
    await tester.tap(find.text(label).first);
    await tester.pumpAndSettle();
  }

  testWidgets('pending_invitation_is_listed_and_revoked_after_confirm', (
    tester,
  ) async {
    server.householdRole = 'owner';
    pend('a');
    pend('b', role: 'guest');
    await openRoster(tester);
    expect(find.text('Pending invitations'), findsOneWidget);
    expect(find.textContaining('used 0 of 1'), findsNWidgets(2));
    expect(find.textContaining('secret-link'), findsNothing);
    await tapText(tester, 'Revoke');
    await tapText(tester, 'Cancel');
    expect(server.revoked, isEmpty);
    await tapText(tester, 'Revoke');
    await tapText(tester, 'Revoke invitation');
    expect(server.revoked, ['a']);
    expect(find.text('Invitation revoked.'), findsOneWidget);
    expect(find.textContaining('used 0 of 1'), findsOneWidget);
  });

  testWidgets('pending_invitations_empty', (tester) async {
    server.householdRole = 'admin';
    await openRoster(tester);
    expect(find.text('No pending invitations.'), findsOneWidget);
  });

  testWidgets('pending_invitations_hidden_from_members', (tester) async {
    pend('a');
    await openRoster(tester);
    expect(find.text('Pending invitations'), findsNothing);
    expect(
      server.requests.where((r) => r.path.endsWith('/invitations')),
      isEmpty,
    );
  });

  testWidgets('pending_invitations_denied', (tester) async {
    server.householdRole = 'admin';
    pend('a');
    server.pendingStatus = 403;
    await openRoster(tester);
    expect(find.textContaining('Access denied'), findsOneWidget);
    expect(find.text('Revoke'), findsNothing);
    expect(find.text('Alex Lake'), findsOneWidget);
  });

  testWidgets('revoke_denied_clears_the_list', (tester) async {
    server.householdRole = 'admin';
    pend('a');
    server.revokeStatus = 403;
    await openRoster(tester);
    await tapText(tester, 'Revoke');
    await tapText(tester, 'Revoke invitation');
    expect(find.textContaining('Access denied'), findsOneWidget);
    expect(find.textContaining('used 0 of 1'), findsNothing);
    expect(find.text('Invitation revoked.'), findsNothing);
  });

  testWidgets('revoke_lost_reply_then_retry', (tester) async {
    server.householdRole = 'owner';
    pend('a');
    server.lostRevokes = 2;
    await openRoster(tester);
    await tapText(tester, 'Revoke');
    server.revokeStatus = 503;
    await tapText(tester, 'Revoke invitation');
    expect(find.textContaining('No confirmation received'), findsOneWidget);
    server.revokeStatus = null;
    await tapText(tester, 'Retry revoke');
    expect(find.textContaining('No confirmation received'), findsOneWidget);
    await tapText(tester, 'Retry revoke');
    expect(find.textContaining('no longer pending'), findsOneWidget);
    expect(find.textContaining('used 0 of 1'), findsNothing);
  });

  testWidgets('revoke_of_a_used_invitation_is_not_claimed', (tester) async {
    server.householdRole = 'owner';
    pend('a');
    await openRoster(tester);
    await tapText(tester, 'Revoke');
    server.pendingInvites.clear();
    await tapText(tester, 'Revoke invitation');
    expect(server.revoked, isEmpty);
    expect(find.textContaining('no longer pending'), findsOneWidget);
    expect(find.text('Invitation revoked.'), findsNothing);
  });

  testWidgets('new_invitation_appears_without_its_link', (tester) async {
    server.householdRole = 'owner';
    await openRoster(tester);
    server.onInvite = () => pend('a');
    await createInvite(tester);
    expect(find.textContaining('used 0 of 1'), findsOneWidget);
    expect(find.textContaining('test-link'), findsNothing);
  });

  Future<void> openSessions(WidgetTester tester) async {
    await open(tester);
    await openSettings(tester);
    final tile = find.text('Sessions and devices');
    await tester.ensureVisible(tile);
    await tester.tap(tile);
    await tester.pumpAndSettle();
  }

  for (final (language, scale) in [
    (StubeLanguage.german, 1.0),
    (StubeLanguage.germanFormal, 2.0),
  ]) {
    testWidgets('the_sign_ins_are_in_${language.name}', (tester) async {
      void check() =>
          expectGerman(tester, formal: language == StubeLanguage.germanFormal);
      Future<void> tap(String label) async {
        final button = find.text(label);
        await tester.ensureVisible(button);
        await tester.tap(button);
        await tester.pumpAndSettle();
      }

      await open(tester, textScale: scale, language: language);
      await chooseSettings(tester);
      await settle(
        tester,
        done: () => find.text('Haushalt').evaluate().isNotEmpty,
      );
      await tester.pumpAndSettle();
      await tap('Sitzungen und Geräte');
      expect(find.textContaining('Dieses Gerät'), findsOneWidget);
      check();
      await tap('Abmelden');
      expect(
        find.textContaining(
          RegExp(
            r'^Von Stube web abmelden\? Angemeldet seit \d+\. \S+ \d{4}, \d\d:\d\d\.$',
          ),
        ),
        findsOneWidget,
      );
      check();
      await tap('Jetzt abmelden');
      expect(server.sessionDeletes, 1);
      check();
      for (final status in [403, 500]) {
        server.listSessionsStatus = status;
        await tap('Neu laden');
        expect(find.byType(StubeMessageBlock), findsOneWidget);
        check();
      }
    });
  }

  testWidgets('review_and_end_another_session', (tester) async {
    await openSessions(tester);
    expect(find.textContaining('This device'), findsOneWidget);
    expect(find.text('Sign out'), findsOneWidget);
    await tester.tap(find.text('Sign out'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Sign out Stube web signed in'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(server.sessionDeletes, 0);
    await tester.tap(find.text('Sign out'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Confirm sign out'));
    await tester.pumpAndSettle();
    expect(server.sessionDeletes, 1);
    expect(
      server.requests.where((r) => r.path.endsWith('/sessions')),
      hasLength(2),
    );
    expect(find.text('Stube web'), findsNothing);
    expect(find.textContaining('This device'), findsOneWidget);
    expect(signedOut, isEmpty);
    expect(server.handoffs, isEmpty);
  });

  testWidgets('same_client_sign_out_names_include_time', (tester) async {
    server.sameClient = true;
    await openSessions(tester);
    final target = find.bySemanticsLabel(
      RegExp('Sign out Stube web signed in .*2026'),
    );
    expect(
      find.bySemanticsLabel(RegExp('Sign out Stube web signed in .*2025')),
      findsOneWidget,
    );
    await tester.tap(target);
    await tester.pumpAndSettle();
    expect(
      find.textContaining(RegExp('Sign out Stube web signed in .*2026')),
      findsOneWidget,
    );
  });

  testWidgets('lost_sign_out_reply_reloads_without_another_delete', (
    tester,
  ) async {
    server.loseDeleteResponses = true;
    await openSessions(tester);
    await tester.tap(find.text('Sign out'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Confirm sign out'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Could not verify'), findsOneWidget);
    expect(server.deleteKeys, hasLength(2));
    expect(server.deleteKeys.first, isNotNull);
    expect(server.deleteKeys.last, server.deleteKeys.first);
    await tester.tap(find.text('Reload'));
    await tester.pumpAndSettle();
    expect(server.sessionDeletes, 2);
    expect(find.text('Stube web'), findsNothing);
    expect(find.textContaining('This device'), findsOneWidget);
  });

  testWidgets('session_denials_require_reload', (tester) async {
    server.listSessionsStatus = 403;
    await openSessions(tester);
    expect(find.textContaining('Access denied'), findsOneWidget);
    server.listSessionsStatus = null;
    await tester.tap(find.text('Reload'));
    await tester.pumpAndSettle();
    server.endSessionStatus = 403;
    await tester.tap(find.text('Sign out'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Confirm sign out'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Access denied'), findsOneWidget);
    expect(find.text('Stube web'), findsNothing);
    await tester.tap(find.text('Reload'));
    await tester.pumpAndSettle();
    expect(find.text('Stube web'), findsOneWidget);
    expect(find.text('Confirm sign out'), findsNothing);
    expect(server.sessionDeletes, 1);
  });

  testWidgets('the_switch_is_confirmed_in_german', (tester) async {
    await open(tester, language: StubeLanguage.german);
    await chooseSettings(tester);
    await settle(
      tester,
      done: () => find.text('Haushalt').evaluate().isNotEmpty,
    );
    await tester.tap(find.text('Haushalt'));
    await tester.pumpAndSettle();
    await choose(tester, 'Cabin');
    final said = find.textContaining('Jetzt bei „Cabin“');
    await settle(tester, done: () => said.evaluate().isNotEmpty);
    expect(said, findsOneWidget);
  });

  testWidgets('switch_household_rebuilds_destinations_without_old_cache', (
    tester,
  ) async {
    await open(tester);
    expect(barLabels(tester), ['Files', 'Settings']);
    expect(server.modulesRequests(), 1);

    await openSettings(tester);
    await openChooser(tester);
    await choose(tester, 'Cabin');
    await settle(tester, done: () => inBar('Music').evaluate().isNotEmpty);
    await tester.pumpAndSettle();

    expect(barLabels(tester), ['Music', 'Notes', 'Settings']);
    expect(find.text('Files'), findsNothing);
    expect(server.exchanges, [cabinId]);
    final reads = server.requests.where((r) => r.path.endsWith('/modules'));
    expect(
      reads.map((r) => r.household),
      [homeId, cabinId],
      reason:
          'the new list is read with the new household\'s token, never reused',
    );
    expect(find.text('Switched to Cabin'), findsOneWidget);

    await openSettings(tester);
    expect(find.text('Cabin'), findsOneWidget);
    expect(find.text('Flat'), findsNothing);

    await tester.tap(find.text('Modules'));
    await tester.pumpAndSettle();
    expect(find.text('https://home.example.org/app/music'), findsOneWidget);
    expect(find.text('https://home.example.org/app/files'), findsNothing);
    expect(server.modulesRequests(), 2);
  });

  testWidgets('settings_names_the_current_household_and_the_chooser_marks_it', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await open(tester);
    await openSettings(tester);

    expect(find.text('Household'), findsOneWidget);
    expect(find.text('Flat'), findsOneWidget);
    await openChooser(tester);

    expect(find.text('Switch household'), findsOneWidget);
    expect(find.byType(StubeFilterField), findsNothing);
    final home = tester.getSemantics(row('Flat')).getSemanticsData();
    final cabin = tester.getSemantics(row('Cabin')).getSemanticsData();
    expect(home.flagsCollection.isSelected, Tristate.isTrue);
    expect(cabin.flagsCollection.isSelected, isNot(Tristate.isTrue));
    expect(cabin.hasAction(SemanticsAction.tap), isTrue);
    semantics.dispose();
  });

  testWidgets('filter_households_then_switch', (tester) async {
    server.members['stube:core:household:lake'] = 'Lake';
    await open(tester);
    await openSettings(tester);
    await openChooser(tester);
    final requests = server.requests.length;
    tester.view.viewInsets = const FakeViewPadding(bottom: 360);
    await tester.enterText(find.byType(TextField), '  aBI ');
    await tester.pumpAndSettle();
    expect(row('Flat'), findsNothing);
    expect(row('Lake'), findsNothing);
    expect(row('Cabin'), findsOneWidget);
    expect(tester.getBottomLeft(row('Cabin')).dy, lessThan(844 - 360));
    expect(server.requests, hasLength(requests));
    expect(server.exchanges, isEmpty);
    await choose(tester, 'Cabin');
    await settle(tester, done: () => inBar('Music').evaluate().isNotEmpty);
    expect(server.exchanges, [cabinId]);
  });

  testWidgets('clear_household_filter_and_dismiss', (tester) async {
    server.members['stube:core:household:lake'] = 'Lake';
    await open(tester);
    await openSettings(tester);
    await openChooser(tester);
    final field = find.byType(TextField);
    await tester.enterText(field, 'unknown');
    await tester.pumpAndSettle();
    expect(find.text('No matching households'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(row('Flat'), findsOneWidget);
    await tester.enterText(field, 'lake');
    await tester.pump();
    await tester.tap(find.byTooltip('Clear household filter'));
    await tester.pumpAndSettle();
    expect(row('Cabin'), findsOneWidget);
    await tester.enterText(field, 'lake');
    await tester.pump();
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    await openChooser(tester);
    expect(row('Cabin'), findsOneWidget);
    expect(server.exchanges, isEmpty);
  });

  testWidgets('choosing_the_current_household_changes_nothing', (tester) async {
    await open(tester);
    await openSettings(tester);
    await openChooser(tester);
    await choose(tester, 'Flat');
    await tester.pumpAndSettle();

    expect(server.exchanges, isEmpty);
    expect(server.modulesRequests(), 1);
    expect(find.byType(StubeSheet), findsNothing);
  });

  void resume(WidgetTester tester) {
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
  }

  testWidgets('old_household_denial_does_not_interrupt_a_switch', (
    tester,
  ) async {
    await open(tester);
    await openSettings(tester);
    final slow = server.holdNextModules = Completer<void>();
    resume(tester);
    await tester.pump();
    expect(server.modulesRequests(), 2);

    final gate = server.holdExchange = Completer<void>();
    await openChooser(tester);
    await choose(tester, 'Cabin');
    await settle(tester, done: () => server.holdExchange == null);
    server.modulesStatus = 403;
    slow.complete();
    await tester.pump();
    await tester.pump();
    expect(find.text('Sign in again'), findsNothing);
    expect(find.text('Switching to Cabin…'), findsOneWidget);

    resume(tester);
    await tester.pump();
    expect(server.modulesRequests(), 2);
    server.modulesStatus = null;
    gate.complete();
    await settle(tester, done: () => inBar('Music').evaluate().isNotEmpty);
    expect(barLabels(tester), ['Music', 'Notes', 'Settings']);
  });

  testWidgets('a_late_answer_for_the_old_household_is_dropped', (tester) async {
    await open(tester);
    await openSettings(tester);
    // The app returns to the foreground: a list request for Flat is on its way and slow.
    final slow = server.holdNextModules = Completer<void>();
    resume(tester);
    await tester.pump();

    await openChooser(tester);
    await choose(tester, 'Cabin');
    await settle(tester, done: () => inBar('Music').evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    expect(barLabels(tester), ['Music', 'Notes', 'Settings']);

    slow.complete();
    await tester.pumpAndSettle();

    expect(barLabels(tester), [
      'Music',
      'Notes',
      'Settings',
    ], reason: 'Flat\'s late answer must not put Files back');
    expect(find.text('Files'), findsNothing);
  });

  for (final scenario in ['switched', 'refused', 'queued_resume']) {
    testWidgets('resume_during_switch_checks_settled_home_$scenario', (
      tester,
    ) async {
      final refused = scenario != 'switched';
      final lookup = scenario == 'queued_resume' ? Completer<void>() : null;
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      final homes = <String?>[];
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        const MethodChannel('dev.stube.general/offline'),
        (call) async {
          homes.add(session.tokens.household);
          await lookup?.future;
          return null;
        },
      );
      await open(tester);
      await openSettings(tester);
      final gate = server.holdExchange = Completer<void>();
      await openChooser(tester);
      homes.clear();
      void resume() {
        tester.binding.handleAppLifecycleStateChanged(
          AppLifecycleState.inactive,
        );
        tester.binding.handleAppLifecycleStateChanged(
          AppLifecycleState.resumed,
        );
      }

      if (lookup != null) resume();
      if (refused) server.members.remove(cabinId);
      await choose(tester, 'Cabin');
      await settleOrFail(
        tester,
        done: () => find.text('Switching to Cabin…').evaluate().isNotEmpty,
        what: 'switch',
      );
      if (lookup == null) resume();
      await tester.pump();
      expect(homes, isEmpty);
      gate.complete();
      await settleOrFail(
        tester,
        done: () => find.text('Switching to Cabin…').evaluate().isEmpty,
        what: 'settled switch',
      );
      lookup?.complete();
      await tester.pumpAndSettle();
      expect(homes, [refused ? homeId : cabinId]);
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));
  }

  testWidgets('the_old_household_is_hidden_while_the_switch_runs', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await open(tester);
    await openSettings(tester);
    final gate = server.holdExchange = Completer<void>();
    await openChooser(tester);
    await choose(tester, 'Cabin');
    await settle(
      tester,
      done: () => find.text('Switching to Cabin…').evaluate().isNotEmpty,
    );

    expect(find.text('Switching to Cabin…'), findsOneWidget);
    expect(find.text('Sign out').hitTestable(), findsNothing);
    expect(find.semantics.byLabel('Sign out'), findsNothing);

    gate.complete();
    await settle(tester, done: () => inBar('Music').evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    expect(barLabels(tester), ['Music', 'Notes', 'Settings']);
    semantics.dispose();
  });

  testWidgets(
    'a_household_the_account_left_is_refused_and_the_current_one_stays',
    (tester) async {
      server.members['stube:core:household:lake'] = 'Lake';
      await open(tester);
      await openSettings(tester);
      await openChooser(tester);
      await tester.enterText(find.byType(TextField), 'cab');
      await tester.pumpAndSettle();
      // Another admin removed the account from Cabin after the list was read.
      server.members.remove(cabinId);
      await choose(tester, 'Cabin');
      await settle(
        tester,
        done: () =>
            find.textContaining('no longer a member').evaluate().isNotEmpty,
      );
      await tester.pumpAndSettle();

      expect(
        find.text(
          'You are no longer a member of Cabin. It was taken off your list.',
        ),
        findsOneWidget,
      );
      expect(find.text('Flat'), findsOneWidget);
      expect(barLabels(tester), ['Files', 'Settings']);
      expect(
        server.modulesRequests(),
        2,
        reason: 'Flat is retained and its modules are read again once',
      );
      expect(session.tokens.household, homeId);

      await openChooser(tester);
      expect(row('Cabin'), findsNothing);
      expect(row('Flat'), findsOneWidget);
      expect(row('Lake'), findsOneWidget);
    },
  );

  testWidgets('refused_household_stays_removed_when_refresh_fails', (
    tester,
  ) async {
    server.members['stube:core:household:lake'] = 'Lake';
    await open(tester);
    await openSettings(tester);
    await openChooser(tester);
    server.members.remove(cabinId);
    server.householdsStatus = 503;
    await choose(tester, 'Cabin');
    await settle(
      tester,
      done: () =>
          server.requests
              .where((r) => r.path.endsWith('/me/households'))
              .length >=
          3,
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('no longer a member'), findsOneWidget);
    await openChooser(tester);
    expect(row('Lake'), findsOneWidget);
    expect(row('Cabin'), findsNothing);
    expect(session.tokens.household, homeId);
  });

  testWidgets('refresh_drops_retry_for_removed_household', (tester) async {
    await open(tester);
    await openSettings(tester);
    await openChooser(tester);
    server.exchangeRefusal = (status: 503, error: 'temporarily_unavailable');
    server.members.remove(cabinId);
    server.members['stube:core:household:lake'] = 'Cabin';
    await choose(tester, 'Cabin');
    await settle(
      tester,
      done: () =>
          server.requests
              .where((r) => r.path.endsWith('/me/households'))
              .length >=
          3,
    );
    await tester.pumpAndSettle();
    expect(find.text('Try again'), findsNothing);
    expect(find.textContaining('no longer a member'), findsOneWidget);
    expect(session.tokens.household, homeId);
    expect(server.exchanges, [cabinId]);
  });

  testWidgets('a_failed_switch_keeps_the_household_and_try_again_switches', (
    tester,
  ) async {
    await open(tester);
    await openSettings(tester);
    server.exchangeRefusal = (status: 503, error: 'temporarily_unavailable');
    await openChooser(tester);
    await choose(tester, 'Cabin');
    await settle(
      tester,
      done: () => find.textContaining("Couldn't switch").evaluate().isNotEmpty,
    );
    await tester.pumpAndSettle();

    expect(
      find.text("Couldn't switch to Cabin. You're still in Flat."),
      findsOneWidget,
    );
    expect(barLabels(tester), ['Files', 'Settings']);
    expect(session.tokens.household, homeId);

    server.exchangeRefusal = null;
    await tester.tap(find.text('Try again'));
    await settle(
      tester,
      done: () =>
          inBar('Music').evaluate().isNotEmpty &&
          barLabels(tester).contains('Music'),
    );
    await tester.pumpAndSettle();

    expect(barLabels(tester), ['Music', 'Notes', 'Settings']);
    expect(server.exchanges, [cabinId, cabinId]);
  });

  testWidgets('a_switch_that_needs_a_sign_in_stays_and_offers_it', (
    tester,
  ) async {
    await open(tester);
    await openSettings(tester);
    server.exchangeRefusal = (status: 400, error: 'login_required');
    await openChooser(tester);
    await choose(tester, 'Cabin');
    await settle(
      tester,
      done: () =>
          server.requests
              .where((r) => r.path.endsWith('/me/households'))
              .length >=
          3,
    );
    await tester.pumpAndSettle();

    expect(
      find.text(
        "Cabin needs you to sign in again before you can open it. You're still in Flat.",
      ),
      findsOneWidget,
    );
    expect(barLabels(tester), ['Files', 'Settings']);
    expect(session.tokens.household, homeId);
    expect(find.text('Try again'), findsNothing);
    expect(signInAgain, 0);

    await tester.tap(find.text('Sign in again'));
    expect(signInAgain, 1);
    expect(server.exchanges, [cabinId]);
  });

  testWidgets('a_revoked_sign_in_during_a_switch_ends_the_session', (
    tester,
  ) async {
    await open(tester);
    await openSettings(tester);
    server.exchangeRefusal = (status: 400, error: 'invalid_grant');
    await openChooser(tester);
    await choose(tester, 'Cabin');
    await settle(tester, done: () => signedOut.isNotEmpty);

    expect(signedOut, ['Sign in again to continue.']);
  });

  testWidgets('a_household_list_that_fails_says_so_and_try_again_reads_it', (
    tester,
  ) async {
    server.householdsStatus = 503;
    await open(tester);
    await chooseSettings(tester);
    await settle(
      tester,
      done: () => find
          .textContaining("Couldn't load your households")
          .evaluate()
          .isNotEmpty,
    );
    await tester.pumpAndSettle();

    expect(find.text("Couldn't load your households."), findsOneWidget);
    expect(find.text('Flat'), findsNothing);

    server.householdsStatus = null;
    await tester.tap(find.text('Try again'));
    await settle(tester, done: () => find.text('Flat').evaluate().isNotEmpty);
    await tester.pumpAndSettle();

    expect(find.text('Flat'), findsOneWidget);
    expect(find.text("Couldn't load your households."), findsNothing);
  });

  testWidgets('a_household_list_the_token_may_not_read_offers_sign_in_again', (
    tester,
  ) async {
    server.householdsStatus = 403;
    await open(tester);
    await chooseSettings(tester);
    await settle(
      tester,
      done: () => find.text('Sign in again').evaluate().isNotEmpty,
    );
    await tester.pumpAndSettle();

    expect(find.text('Flat'), findsNothing);
    await tester.tap(find.text('Sign in again'));
    expect(signInAgain, 1);
  });

  testWidgets('refresh_households_finds_new_membership_without_switching', (
    tester,
  ) async {
    server.members.remove(cabinId);
    await open(tester);
    await openSettings(tester);
    server.members[cabinId] = 'Cabin';
    server.members[homeId] = 'Home';
    await tester.tap(find.byTooltip('Refresh households'));
    await settle(tester, done: () => find.text('Home').evaluate().isNotEmpty);
    await openChooser(tester);
    expect(row('Cabin'), findsOneWidget);
    expect(row('Flat'), findsNothing);
    expect(server.exchanges, isEmpty);
    expect(server.modulesRequests(), 1);
    expect(session.tokens.household, homeId);
  });

  testWidgets('refresh_households_denied_removes_choices', (tester) async {
    await open(tester);
    await openSettings(tester);
    server.householdsStatus = 403;
    await tester.tap(find.byTooltip('Refresh households'));
    await settle(
      tester,
      done: () => find.text('Sign in again').evaluate().isNotEmpty,
    );
    expect(find.text('Household'), findsNothing);
    expect(find.text('Flat'), findsNothing);
    expect(find.byTooltip('Refresh households'), findsNothing);
    await tester.tap(find.text('Sign in again'));
    expect(signInAgain, 1);
    expect(server.exchanges, isEmpty);
  });

  testWidgets('refresh_households_failure_retries_without_switching', (
    tester,
  ) async {
    await open(tester);
    await openSettings(tester);
    server.householdsStatus = 503;
    await tester.tap(find.byTooltip('Refresh households'));
    await settle(
      tester,
      done: () => find.text('Try again').evaluate().isNotEmpty,
    );
    expect(find.text('Flat'), findsNothing);
    server.householdsStatus = null;
    server.members.remove(cabinId);
    await tester.tap(find.text('Try again'));
    await settle(tester, done: () => find.text('Flat').evaluate().isNotEmpty);
    await tester.tap(find.text('Household'));
    await tester.pumpAndSettle();
    expect(find.byType(StubeSheet), findsNothing);
    expect(server.exchanges, isEmpty);
  });

  testWidgets('one_household_shows_its_name_and_no_chooser', (tester) async {
    server.members.remove(cabinId);
    await open(tester);
    await openSettings(tester);

    expect(find.text('Flat'), findsOneWidget);
    await tester.tap(find.text('Household'));
    await tester.pumpAndSettle();
    expect(find.byType(StubeSheet), findsNothing);
  });

  testWidgets('a_household_with_no_apps_still_offers_the_switch_back', (
    tester,
  ) async {
    server.modules[cabinId] = [];
    await open(tester);
    await openSettings(tester);
    await openChooser(tester);
    await choose(tester, 'Cabin');
    await settle(
      tester,
      done: () => find
          .text('No apps are turned on for this household.')
          .evaluate()
          .isNotEmpty,
    );
    await tester.pumpAndSettle();

    await openSettings(tester);
    expect(barLabels(tester), ['Settings']);
    expect(find.text('Cabin'), findsOneWidget);
    await openChooser(tester);
    expect(row('Flat'), findsOneWidget);
  });

  testWidgets('the_new_households_list_failing_retries_for_that_household', (
    tester,
  ) async {
    await open(tester);
    await openSettings(tester);
    server.modulesStatus = 503;
    await openChooser(tester);
    await choose(tester, 'Cabin');
    await settle(tester, done: () => find.text('Retry').evaluate().isNotEmpty);
    await tester.pumpAndSettle();

    expect(find.text('Files'), findsNothing);

    server.modulesStatus = null;
    await tester.tap(find.text('Retry'));
    await tester.pumpAndSettle();

    expect(barLabels(tester), ['Music', 'Notes', 'Settings']);
    final reads = server.requests.where((r) => r.path.endsWith('/modules'));
    expect(reads.map((r) => r.household), [homeId, cabinId, cabinId]);
  });

  testWidgets('the_chooser_fits_at_twice_the_text_size', (tester) async {
    await open(tester, textScale: 2);
    await openSettings(tester);
    await openChooser(tester);

    expect(tester.takeException(), isNull);
    expect(row('Cabin'), findsOneWidget);
  });
}
