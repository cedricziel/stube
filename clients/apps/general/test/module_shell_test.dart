import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/fixture.dart';

Map<String, Object?> module(
  String id, {
  String? name,
  String icon = 'folder',
  bool enabled = true,
  bool nav = true,
}) => {
  'id': id,
  'version': '0.1.0',
  'protocols': <String>[],
  'enabled': enabled,
  if (enabled)
    'surface': {
      if (nav) 'nav': {'name': name ?? id, 'icon': icon},
      'routes': <String>[],
      'open_with': <Object>[],
      'share_targets': <Object>[],
    },
};

/// The server's module list, changed by a test between two refreshes.
class ModuleList {
  List<Map<String, Object?>> items = [];
  int status = 200;
  String problem = 'forbidden';
  final requests = <http.Request>[];

  http.Client get client => MockClient((request) async {
    requests.add(request);
    if (status != 200) {
      return http.Response(
        jsonEncode({
          'type': 'urn:stube:problem:$problem',
          'title': problem,
          'status': status,
        }),
        status,
        headers: {'content-type': 'application/problem+json'},
      );
    }
    return http.Response(
      jsonEncode({'items': items}),
      200,
      headers: {'content-type': 'application/json'},
    );
  });
}

void main() {
  late Phone phone;
  late AccountSession session;
  late ModuleList list;
  var signInAgain = 0;
  var signedOut = 0;

  setUp(() async {
    phone = await Phone.create();
    session = (await phone.seed())!;
    list = ModuleList()
      ..items = [
        module('music', name: 'Music', icon: 'music'),
        module('files', name: 'Files'),
        module('photos', name: 'Photos', icon: 'image'),
      ];
    signInAgain = 0;
    signedOut = 0;
  });

  tearDown(() => phone.dispose());

  Future<void> open(WidgetTester tester) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: ModuleShell(
          session: session,
          sessions: phone.sessions(),
          httpClient: list.client,
          onSignInAgain: () => signInAgain++,
          onSignedOut: (_, _) => signedOut++,
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  Finder inBar(String label) => find.descendant(
    of: find.byType(NavigationBar),
    matching: find.text(label),
  );

  Future<void> backgroundAndBack(WidgetTester tester) async {
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pumpAndSettle();
  }

  testWidgets('three_modules_render_three_destinations_by_name', (
    tester,
  ) async {
    await open(tester);

    final labels = tester
        .widgetList<NavigationDestination>(find.byType(NavigationDestination))
        .map((d) => d.label)
        .toList();
    expect(labels, ['Files', 'Music', 'Photos', 'Settings']);
    expect(list.requests.single.url.path, '/api/v1/household/modules');
    expect(
      list.requests.single.headers['authorization'],
      'Bearer $accessToken',
      reason: 'the active account reads its own household',
    );
  });

  testWidgets('disabled_open_module_moves_to_first_with_message', (
    tester,
  ) async {
    await open(tester);
    await tester.tap(inBar('Music'));
    await tester.pumpAndSettle();
    expect(find.text('Music'), findsWidgets);

    list.items = [
      module('music', enabled: false),
      module('files', name: 'Files'),
      module('photos', name: 'Photos', icon: 'image'),
    ];
    await backgroundAndBack(tester);

    expect(inBar('Music'), findsNothing);
    expect(find.text('Music was turned off'), findsOneWidget);
    final bar = tester.widget<NavigationBar>(find.byType(NavigationBar));
    expect(bar.selectedIndex, 0, reason: 'the first destination is open');
    expect(inBar('Files'), findsOneWidget);
  });

  testWidgets('a_module_turned_off_while_another_is_open_leaves_quietly', (
    tester,
  ) async {
    await open(tester);
    await tester.tap(inBar('Photos'));
    await tester.pumpAndSettle();

    list.items = [
      module('files', name: 'Files'),
      module('photos', name: 'Photos', icon: 'image'),
    ];
    await backgroundAndBack(tester);

    expect(inBar('Music'), findsNothing);
    expect(find.textContaining('was turned off'), findsNothing);
    expect(
      tester.widget<NavigationBar>(find.byType(NavigationBar)).selectedIndex,
      1,
      reason: 'Photos stays open',
    );
  });

  testWidgets('module_list_forbidden_restarts_sign_in', (tester) async {
    list.status = 403;
    await open(tester);

    expect(find.byType(StubeProblemView), findsOneWidget);
    expect(find.byType(NavigationBar), findsNothing);
    expect(find.text('Try again'), findsNothing, reason: 'it would not change');

    await tester.tap(find.text('Sign in again'));
    await tester.pump();

    expect(signInAgain, 1);
    expect(signedOut, 0, reason: 'the account is kept until sign-in succeeds');
  });

  testWidgets('foreground_resume_refreshes_the_module_list', (tester) async {
    await open(tester);
    expect(list.requests, hasLength(1));
    expect(inBar('Music'), findsOneWidget);

    list.items = [
      module('files', name: 'Files'),
      module('notes', name: 'Notes', icon: 'file-text'),
    ];
    await backgroundAndBack(tester);

    expect(list.requests, hasLength(2));
    expect(inBar('Notes'), findsOneWidget);
    expect(inBar('Music'), findsNothing);
  });

  testWidgets('a_refresh_that_fails_keeps_the_destinations_it_had', (
    tester,
  ) async {
    await open(tester);

    list.status = 503;
    list.problem = 'unavailable';
    await backgroundAndBack(tester);

    expect(inBar('Files'), findsOneWidget);
    expect(inBar('Music'), findsOneWidget);
    expect(find.text("Couldn't refresh your apps."), findsOneWidget);
  });

  testWidgets('unknown_icon_falls_back_to_the_generic_module_icon', (
    tester,
  ) async {
    list.items = [module('notes', name: 'Notes', icon: 'no-such-icon')];
    await open(tester);

    expect(inBar('Notes'), findsOneWidget);
    expect(
      StubeIcon.sourceOf('no-such-icon'),
      StubeIcon.sourceOf(StubeIcon.fallback),
    );
    final icons = tester.widgetList<StubeIcon>(
      find.descendant(
        of: find.byType(NavigationBar),
        matching: find.byType(StubeIcon),
      ),
    );
    expect(icons.map((i) => i.name), contains('no-such-icon'));
  });

  testWidgets(
    'a_household_with_no_nav_modules_shows_settings_and_an_empty_state',
    (tester) async {
      list.items = [
        module('files', nav: false),
        module('music', enabled: false),
      ];
      await open(tester);

      expect(find.byType(NavigationBar), findsNothing, reason: 'only Settings');
      expect(
        find.text('No apps are turned on for this household.'),
        findsOneWidget,
      );
      expect(find.text('Signed in as Alex'), findsOneWidget);
      expect(inBar('Files'), findsNothing);
      expect(inBar('Music'), findsNothing);
    },
  );

  testWidgets('settings_is_the_account_page_with_sign_out', (tester) async {
    await open(tester);

    await tester.tap(inBar('Settings'));
    await tester.pumpAndSettle();

    expect(find.text('Signed in as Alex'), findsOneWidget);
    expect(find.text('Sign out'), findsOneWidget);
  });
}
