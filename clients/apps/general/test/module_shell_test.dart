import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/mac_enrollment.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/desktop_folder.dart' show digest;
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/home.dart';
import 'support/household_server.dart' show accessFor;

Map<String, Object?> backupUpdateReport(String? outcome, {String? reason}) => {
  'backup': null,
  'alert': null,
  'last_update': outcome == null
      ? null
      : {'at': '2026-01-20T09:00:00Z', 'outcome': outcome, 'reason': reason},
};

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
        module('photos', name: 'Photos', icon: 'photos'),
      ];
    signInAgain = 0;
    signedOut = 0;
  });

  tearDown(() => phone.dispose());

  Future<void> open(
    WidgetTester tester, {
    http.Client? client,
    bool settled = true,
    StubeLanguage language = StubeLanguage.english,
  }) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (_, child) =>
            StubeLanguageScope(language: language, child: child!),
        home: ModuleShell(
          session: session,
          sessions: phone.sessions(),
          httpClient: client ?? list.client,
          webSession: WebSessionCleanup(FakeCookieStore()),
          onSignInAgain: () => signInAgain++,
          onSignedOut: (_, _) => signedOut++,
        ),
      ),
    );
    settled ? await tester.pumpAndSettle() : await tester.pump();
    await leaveHome(tester);
  }

  /// The household's module list reads; Home reads the households too.
  Iterable<http.BaseRequest> moduleReads() =>
      list.requests.where((r) => r.url.path == '/api/v1/household/modules');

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
    expect(labels, ['Home', 'Files', 'Music', 'More']);
    expect(moduleReads(), hasLength(1));
    expect(
      moduleReads().single.headers['authorization'],
      'Bearer $accessToken',
      reason: 'the active account reads its own household',
    );
  });

  testWidgets('module_icons_follow_navigation_across_widths', (tester) async {
    list.items.addAll([
      module('contacts', name: 'Contacts', icon: 'user'),
      module('tasks', name: 'Tasks', icon: 'list'),
    ]);
    await open(tester);

    void checkIcons(Type container, List<String> names) {
      final icons = tester.widgetList<StubeIcon>(
        find.descendant(
          of: find.byType(container),
          matching: find.byType(StubeIcon),
        ),
      );
      expect(icons.map((icon) => icon.name), names);
      expect({
        for (final icon in icons) StubeIcon.sourceOf(icon.name),
        StubeIcon.sourceOf(StubeIcon.fallback),
      }, hasLength(names.length + 1));
      for (final icon in icons) {
        expect(
          tester.getSize(find.byWidget(icon)).shortestSide,
          greaterThan(0),
        );
      }
    }

    tester.view.physicalSize = const Size(320, 568);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpAndSettle();
    checkIcons(NavigationBar, ['household', 'user', 'folder', 'menu']);
    await tester.tap(inBar('More'));
    await tester.pumpAndSettle();
    const all = [
      'household',
      'user',
      'folder',
      'music',
      'photos',
      'list',
      'settings',
    ];
    checkIcons(StubeSheet, all);
    tester.view.physicalSize = const Size(320, 360);
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Settings'));
    await tester.pumpAndSettle();
    expect(find.text('Settings').hitTestable(), findsOneWidget);
    await tester.tap(find.text('Tasks'));
    await tester.pumpAndSettle();
    for (final size in [const Size(820, 1180), const Size(1280, 800)]) {
      tester.view.physicalSize = size;
      await tester.pumpAndSettle();
      checkIcons(NavigationRail, all);
    }
  });

  for (final denied in [false, true]) {
    testWidgets('refresh_closes_stale_app_choices denied=$denied', (
      tester,
    ) async {
      list.items.add(module('tasks', name: 'Tasks', icon: 'list'));
      await open(tester);
      await tester.tap(inBar('More'));
      await tester.pumpAndSettle();
      expect(find.text('All apps'), findsOneWidget);
      if (denied) {
        list.status = 403;
      } else {
        list.items.removeLast();
      }
      await backgroundAndBack(tester);
      expect(find.text('All apps'), findsNothing);
      expect(find.text('Tasks'), findsNothing);
    });
  }

  testWidgets('disabled_open_module_moves_to_first_with_message', (
    tester,
  ) async {
    await open(tester);
    await tester.tap(inBar('Music'));
    await tester.pumpAndSettle();
    expect(find.text('Music'), findsWidgets);

    list.items = [
      module('music', name: 'Music', enabled: false),
      module('files', name: 'Files'),
      module('photos', name: 'Photos', icon: 'photos'),
    ];
    await backgroundAndBack(tester);

    expect(inBar('Music'), findsNothing);
    expect(find.text('Music was turned off'), findsOneWidget);
    final bar = tester.widget<NavigationBar>(find.byType(NavigationBar));
    expect(bar.selectedIndex, 0, reason: 'Home takes its place');
    expect(inBar('Files'), findsOneWidget);
  });

  testWidgets('a_module_turned_off_while_another_is_open_leaves_quietly', (
    tester,
  ) async {
    await open(tester);
    await tester.tap(inBar('More'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Photos').last);
    await tester.pumpAndSettle();

    list.items = [
      module('files', name: 'Files'),
      module('photos', name: 'Photos', icon: 'photos'),
    ];
    await backgroundAndBack(tester);

    expect(inBar('Music'), findsNothing);
    expect(find.textContaining('was turned off'), findsNothing);
    expect(
      tester.widget<NavigationBar>(find.byType(NavigationBar)).selectedIndex,
      2,
      reason: 'Photos stays open',
    );
  });

  for (final refreshFails in [false, true]) {
    testWidgets('turn_on_writes_the_choice refresh_fails=$refreshFails', (
      tester,
    ) async {
      list.items = [
        module('files', name: 'Files'),
        module('calendar', name: 'Calendar', enabled: false),
      ];
      if (refreshFails) {
        list
          ..statusAfterTurnOn = 503
          ..problem = 'unavailable';
      }
      await open(tester);
      await chooseSettings(tester);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Modules'));
      await tester.pumpAndSettle();

      await tester.tap(find.bySemanticsLabel('Turn on Calendar'));
      await tester.pumpAndSettle();

      final write = list.requests.singleWhere((r) => r.method == 'PUT');
      expect(write.url.path, '/api/v1/household/modules/calendar');
      expect(jsonDecode(write.body), {'enabled': true});
      expect(write.headers['idempotency-key'], isNotEmpty);
      expect(list.requests.last.method, 'GET', reason: 'the list is reread');
      expect(find.bySemanticsLabel('Turn on Calendar'), findsNothing);
      expect(find.bySemanticsLabel('Open Calendar in browser'), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(inBar('Calendar'), findsOneWidget);
    });
  }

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
    expect(moduleReads(), hasLength(1));
    expect(inBar('Music'), findsOneWidget);

    list.items = [
      module('files', name: 'Files'),
      module('notes', name: 'Notes', icon: 'file-text'),
    ];
    await backgroundAndBack(tester);

    expect(moduleReads(), hasLength(2));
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
        module('music', name: 'Music', enabled: false),
      ];
      await open(tester);
      // open() left Home for Settings, the only other destination.
      await tester.tap(inBar('Home'));
      await tester.pumpAndSettle();

      expect(inBar('Files'), findsNothing);
      expect(inBar('Settings'), findsOneWidget);
      expect(
        find.text('No apps are turned on for this household.'),
        findsOneWidget,
      );
      await tester.tap(inBar('Settings'));
      await tester.pumpAndSettle();
      expect(find.text('Signed in as Alex'), findsOneWidget);
      expect(inBar('Files'), findsNothing);
      expect(inBar('Music'), findsNothing);
    },
  );

  testWidgets('quick_resume_rechecks_after_cancelled_lookup', (tester) async {
    final lookup = Completer<void>();
    var calls = 0;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      const MethodChannel('dev.stube.general/offline'),
      (call) async {
        calls++;
        await lookup.future;
        return null;
      },
    );
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await open(tester);
    expect(calls, 1);
    await backgroundAndBack(tester);
    expect(calls, 1);
    lookup.complete();
    await tester.pumpAndSettle();
    expect(calls, 2);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  Future<void> networkReturns(WidgetTester tester) =>
      tester.binding.defaultBinaryMessenger.handlePlatformMessage(
        'dev.stube.general/reconnect',
        const StandardMethodCodec().encodeMethodCall(
          const MethodCall('online'),
        ),
        (_) {},
      );

  /// A new process that only keeps what the last one saved.
  Future<http.Client> restart(
    WidgetTester tester, {
    required bool Function() online,
    String household = 'stube:identity:household:h1',
  }) async {
    final access = accessFor(household);
    final server = MockClient((request) async {
      if (!online()) throw http.ClientException('offline');
      if (request.url.path == '/oauth/token') {
        return http.Response(
          jsonEncode({
            'access_token': access,
            'refresh_token': 'refresh-SECRET-2',
            'expires_in': 600,
          }),
          200,
        );
      }
      // The 401 is what makes Hub refresh its token.
      return request.headers['authorization'] == 'Bearer $access'
          ? http.Response.fromStream(
              await list.client.send(
                http.Request(request.method, request.url)
                  ..headers.addAll(request.headers)
                  ..bodyBytes = request.bodyBytes,
              ),
            )
          : http.Response(
              jsonEncode({
                'type': 'urn:stube:problem:unauthenticated',
                'title': 'Unauthenticated',
                'status': 401,
              }),
              401,
              headers: {'content-type': 'application/problem+json'},
            );
    });
    session = (await real(
      tester,
      () => AccountSessions(
        base: phone.accounts,
        secrets: phone.secrets,
        hooks: const AccountSignOutHooks.none(),
        httpClient: server,
      ).restore([serverAt(home)]),
    )).sessions.single;
    expect(session.tokens.household, isNull);
    return server;
  }

  for (final signal in ['network', 'retry']) {
    testWidgets('reopened_hub_checks_its_folder after $signal', (tester) async {
      var online = false;
      final server = await restart(tester, online: () => online);
      final calls = <String>[];
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        const MethodChannel('dev.stube.general/offline'),
        (call) async {
          calls.add(call.method);
          return null;
        },
      );
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await open(tester, client: server);
      await settleOrFail(
        tester,
        done: () => find.text('Retry').evaluate().isNotEmpty,
        what: 'the refused start',
      );
      await settleOrFail(
        tester,
        done: () => calls.isNotEmpty,
        what: 'the lookup for a local stop',
      );
      calls.clear();
      online = true;
      if (signal == 'network') {
        await networkReturns(tester);
      } else {
        await tester.tap(find.text('Retry'));
      }
      await settleOrFail(
        tester,
        done: () => calls.isNotEmpty,
        what: 'the folder check',
      );
      expect(calls, ['current']);
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));
  }

  group('offline restart', () {
    late Map<String, Map<String, String>> paired;
    late List<String> calls;
    late bool online;
    String key(String household) =>
        digest(utf8.encode(jsonEncode([session.record.accountKey, household])));
    const h1 = 'stube:identity:household:h1';
    const h2 = 'stube:identity:household:h2';
    const binding = {
      'folder': 'stube:files:folder:00000000-0000-4000-8000-000000000002',
      'name': 'Stube-Test',
      'identity': '1:2',
      'source': 'Trip',
    };

    setUp(() {
      paired = {};
      calls = [];
      online = false;
    });

    Future<void> start(WidgetTester tester, {String household = h1}) async {
      final server = await restart(
        tester,
        online: () => online,
        household: household,
      );
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        const MethodChannel('dev.stube.general/offline'),
        (call) async {
          final scope = (call.arguments as Map)['scope'];
          calls.add(call.method);
          if (call.method == 'current') return paired[scope];
          if (call.method == 'markControlled') {
            return paired[scope as String] = {
              ...paired[scope]!,
              'controlled': '1',
              'pairing': (call.arguments as Map)['pairing'] as String,
            };
          }
          if (call.method == 'stop') return paired.remove(scope) != null;
          return null;
        },
      );
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.pumpWidget(const SizedBox());
      await open(tester, client: server, settled: false);
      await settleOrFail(
        tester,
        done: () =>
            find.text('Retry').evaluate().isNotEmpty ||
            find.byType(NavigationBar).evaluate().isNotEmpty,
        what: 'the start',
      );
    }

    final offer = find.text('Open offline folder');
    Future<void> openFolder(WidgetTester tester) async {
      await settleOrFail(
        tester,
        done: () => offer.evaluate().isNotEmpty,
        what: 'the way to the folder',
      );
      await tester.tap(offer);
      await settleOrFail(
        tester,
        done: () => find.text('Check now').evaluate().isNotEmpty,
        what: 'the paired folder',
      );
    }

    testWidgets('offline_restart_reaches_local_stop', (tester) async {
      paired[key(h1)] = binding;
      await start(tester);
      await openFolder(tester);
      expect(find.text('Home / Trip'), findsOneWidget);
      await tester.tap(find.text('Stop and keep files'));
      await settleOrFail(
        tester,
        done: () =>
            find.textContaining('Files kept on this Mac').evaluate().isNotEmpty,
        what: 'the local stop',
      );
      expect(paired, isEmpty);
      await tester.pageBack();
      await settleOrFail(
        tester,
        done: () => offer.evaluate().isEmpty,
        what: 'nothing left to stop',
      );
      expect(find.text('Retry'), findsOneWidget);
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

    testWidgets('another_binding_is_never_offered', (tester) async {
      paired[key(h2)] = binding;
      paired['f' * 64] = binding;
      await start(tester);
      await settleOrFail(
        tester,
        done: () => calls.isNotEmpty,
        what: 'the lookup',
      );
      await tester.pumpAndSettle();
      expect(offer, findsNothing);
      expect(calls, everyElement('current'));
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

    testWidgets('a_switched_household_is_remembered', (tester) async {
      online = true;
      await start(tester, household: h2);
      expect(session.tokens.household, h2);
      expect(offer, findsNothing);
      online = false;
      paired[key(h1)] = {...binding, 'source': 'Old'};
      paired[key(h2)] = binding;
      await start(tester);
      await openFolder(tester);
      expect(find.text('Home / Trip'), findsOneWidget);
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

    testWidgets('a_failed_refresh_keeps_the_folder_page', (tester) async {
      paired[key(h1)] = binding;
      await start(tester);
      await openFolder(tester);
      await backgroundAndBack(tester);
      await networkReturns(tester);
      await tester.pumpAndSettle();
      expect(find.text('Stop and keep files'), findsOneWidget);
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

    testWidgets('stop_waits_once_another_household_is_known', (tester) async {
      paired[key(h1)] = binding;
      await start(tester, household: h2);
      final enrollment = MacEnrollment(
        phone.sessions().durableFor(session),
        key(h1),
      );
      await real(tester, () => enrollment.enroll(binding, MacLabel.work));
      await openFolder(tester);
      online = true;
      await networkReturns(tester);
      await settleOrFail(
        tester,
        done: () => session.tokens.household == h2,
        what: 'the household from the server',
      );
      await tester.tap(find.text('Stop and keep files'));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('Another household is active'),
        findsOneWidget,
      );
      expect(paired, hasLength(1));
      expect(calls, isNot(contains('stop')));
      expect(enrollment.stopping().pending, isEmpty);
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

    testWidgets('a_finished_stop_is_never_called_unchanged', (tester) async {
      paired[key(h1)] = binding;
      await start(tester, household: h2);
      await openFolder(tester);
      online = true;
      await tester.tap(find.text('Stop and keep files'));
      await settleOrFail(
        tester,
        done: () => find
            .textContaining('Status could not be shared')
            .evaluate()
            .isNotEmpty,
        what: 'the finished stop',
      );
      expect(session.tokens.household, h2);
      expect(paired, isEmpty);
      expect(find.textContaining('Another household'), findsNothing);
      await tester.pageBack();
      await settleOrFail(
        tester,
        done: () => find.byType(NavigationBar).evaluate().isNotEmpty,
        what: 'the apps, now that the server answers',
      );
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

    testWidgets('a_different_household_ends_the_page', (tester) async {
      paired[key(h1)] = binding;
      await start(tester, household: h2);
      await openFolder(tester);
      online = true;
      list.requests.clear();
      calls.clear();
      await tester.tap(find.text('Check now'));
      await settleOrFail(
        tester,
        done: () => find
            .textContaining('Another household is active')
            .evaluate()
            .isNotEmpty,
        what: 'the explained end',
      );
      expect(session.tokens.household, h2);
      expect(find.text('Stop and keep files'), findsNothing);
      expect(
        list.requests.where((r) => r.url.path.contains('/files/')),
        isEmpty,
      );
      expect(calls, isNot(contains('install')));
      expect(calls, isNot(contains('stop')));
      expect(paired, hasLength(1));
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));
  });

  testWidgets('foreground_checks_paired_folder_outside_settings', (
    tester,
  ) async {
    final messenger = tester.binding.defaultBinaryMessenger;
    final calls = <String>[];
    messenger.setMockMethodCallHandler(
      const MethodChannel('dev.stube.general/offline'),
      (call) async {
        calls.add(call.method);
        return null;
      },
    );
    Future<void> online() async {
      await networkReturns(tester);
      await tester.pumpAndSettle();
    }

    await open(tester);
    final initial = calls.length;
    await backgroundAndBack(tester);
    expect(calls.length, initial + 1);
    await online();
    expect(calls.length, initial + 2);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    await online();
    expect(calls.length, initial + 2);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pumpAndSettle();
    await tester.pumpWidget(const SizedBox());
    await online();
    expect(calls.length, initial + 3);
    expect(calls, everyElement('current'));
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('mac_offline_folder_opens_from_settings', (tester) async {
    await open(tester);
    await chooseSettings(tester);
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Offline folder'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Offline folder'));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(AppBar, 'Offline folder'), findsOneWidget);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('settings_is_the_account_page_with_sign_out', (tester) async {
    await open(tester);

    await chooseSettings(tester);
    await tester.pumpAndSettle();

    expect(find.text('Signed in as Alex'), findsOneWidget);
    expect(find.text('Sign out'), findsOneWidget);
    final tile = tester.widget<StubeValueTile>(
      find.widgetWithText(StubeValueTile, 'Open a link'),
    );
    expect(tile.icon, 'link');
    expect(
      StubeIcon.sourceOf('link'),
      isNot(StubeIcon.sourceOf(StubeIcon.fallback)),
    );
  });

  testWidgets('backup_health_is_private', (tester) async {
    await open(tester);
    await chooseSettings(tester);
    await tester.pumpAndSettle();
    expect(find.text('Backups'), findsNothing);
    expect(
      list.requests.where((r) => r.url.path.endsWith('/system/backup')),
      isEmpty,
    );
  });

  testWidgets('backup_health_in_settings', (tester) async {
    list.instanceAdmin = true;
    list.backupReport = {'backup': null, 'alert': null};
    await open(tester);
    await chooseSettings(tester);
    await tester.pumpAndSettle();
    expect(find.textContaining('No backup recorded yet'), findsOneWidget);
    Future<void> tap(String label) async {
      await tester.ensureVisible(find.text(label));
      await tester.tap(find.text(label));
      await tester.pumpAndSettle();
    }

    for (final (outcome, alert, message) in [
      ('full', 'full', 'destination is full'),
      ('failed', null, 'last attempt failed'),
      ('ok', 'stopped', 'Backups have stopped'),
    ]) {
      list.backupReport = {
        'backup': {
          'last_attempt_at': '2026-01-21T09:00:00Z',
          'last_success_at': '2026-01-11T09:00:00Z',
          'last_outcome': outcome,
        },
        'alert': alert,
      };
      await tap('Check again');
      expect(find.textContaining(message), findsOneWidget);
      expect(find.textContaining('Last good backup'), findsOneWidget);
    }
    await tap('How to recover');
    expect(find.textContaining('empty replacement'), findsOneWidget);
    expect(find.textContaining('app passwords'), findsOneWidget);
    list.backupReport = null;
    await tap('Check again');
    expect(find.textContaining('Last good backup'), findsNothing);
    expect(find.textContaining('empty replacement'), findsNothing);
  });

  for (final (language, failed, again) in [
    (
      StubeLanguage.english,
      "Couldn't load the backup status.",
      'Retry server status',
    ),
    (
      StubeLanguage.german,
      'Der Stand der Backups konnte nicht geladen werden.',
      'Serverstatus neu laden',
    ),
  ]) {
    testWidgets('a_backup_status_that_did_not_load_says_so_${language.name}', (
      tester,
    ) async {
      list
        ..instanceAdmin = true
        ..backupReport = {'backup': 'unreadable'};
      await open(tester, language: language);
      await chooseSettings(tester);
      await tester.pumpAndSettle();
      expect(find.text(failed), findsOneWidget);
      list.backupReport = {'backup': null, 'alert': null};
      await tester.ensureVisible(find.text(again));
      await tester.tap(find.text(again));
      await tester.pumpAndSettle();
      expect(find.text(failed), findsNothing);
      expect(find.text('Backups'), findsOneWidget);
    });
  }

  final backupUpdateCases = [
    (
      StubeLanguage.english,
      'Check again',
      (
        title: 'Last update: ',
        copied: 'with a copy of the database made first.',
        noDestination: 'ran without a copy of the database, because no backup destination is set up.',
        noStep: 'ran without the copy step, so no copy of the database was made first. The backup guide describes how to get one.',
        warning: 'Warning: the last update (',
        reason: 'the backup destination is full',
        noReason: 'no reason recorded',
      ),
    ),
    (
      StubeLanguage.german,
      'Noch einmal prüfen',
      (
        title: 'Letztes Update: ',
        copied: 'Vorher wurde eine Kopie der Datenbank gemacht.',
        noDestination: 'lief ohne Kopie der Datenbank, weil kein Ziel für Backups eingerichtet ist.',
        noStep: 'ohne den Schritt, der vorher eine Kopie der Datenbank macht',
        warning: 'Achtung: Das letzte Update (',
        reason: 'voller Speicher',
        noReason: 'kein Grund verzeichnet',
      ),
    ),
    (
      StubeLanguage.germanFormal,
      'Noch einmal prüfen',
      (
        title: 'Letztes Update: ',
        copied: 'Vorher wurde eine Kopie der Datenbank gemacht.',
        noDestination: 'lief ohne Kopie der Datenbank, weil kein Ziel für Backups eingerichtet ist.',
        noStep: 'ohne den Schritt, der vorher eine Kopie der Datenbank macht',
        warning: 'Achtung: Das letzte Update (',
        reason: 'voller Speicher',
        noReason: 'kein Grund verzeichnet',
      ),
    ),
  ];

  for (final (language, checkAgain, expected) in backupUpdateCases) {
    testWidgets('backup_update_copy_status_in_${language.name}', (
      tester,
    ) async {
      list.instanceAdmin = true;
      list.backupReport = backupUpdateReport('copied');
      await open(tester, language: language);
      await chooseSettings(tester);
      await tester.pumpAndSettle();

      Future<void> recheck(Map<String, Object?> report) async {
        list.backupReport = report;
        await tester.ensureVisible(find.text(checkAgain));
        await tester.tap(find.text(checkAgain));
        await tester.pumpAndSettle();
      }

      expect(find.textContaining(expected.title), findsOneWidget);
      expect(find.textContaining(expected.copied), findsOneWidget);

      await recheck(backupUpdateReport('no_destination'));
      expect(find.textContaining(expected.noDestination), findsOneWidget);

      await recheck(
        backupUpdateReport('without_copy', reason: expected.reason),
      );
      expect(find.textContaining(expected.warning), findsOneWidget);
      expect(find.textContaining(expected.reason), findsOneWidget);
      expect(find.textContaining(expected.noReason), findsNothing);

      await recheck(backupUpdateReport('without_copy'));
      expect(find.textContaining(expected.warning), findsOneWidget);
      expect(find.textContaining(expected.noReason), findsOneWidget);

      await recheck(backupUpdateReport('no_step'));
      expect(find.textContaining(expected.noStep), findsOneWidget);

      await recheck(backupUpdateReport(null));
      expect(find.textContaining(expected.title), findsNothing);
      expect(find.textContaining(expected.warning), findsNothing);

      await recheck(backupUpdateReport('copied'));
      expect(find.textContaining(expected.title), findsOneWidget);
      list.instanceAdmin = false;
      await tester.ensureVisible(find.text(checkAgain));
      await tester.tap(find.text(checkAgain));
      await tester.pumpAndSettle();
      expect(find.textContaining(expected.title), findsNothing);
      expect(find.textContaining(expected.copied), findsNothing);
    });
  }

  testWidgets('the backup report says "Sie" when chosen', (tester) async {
    list.instanceAdmin = true;
    list.backupReport = {
      'backup': {
        'last_attempt_at': '2026-01-21T09:00:00Z',
        'last_success_at': '2026-01-11T09:00:00Z',
        'last_outcome': 'failed',
      },
      'alert': 'stopped',
    };
    await open(tester, language: StubeLanguage.germanFormal);
    await chooseSettings(tester);
    await tester.pumpAndSettle();

    expect(
      find.textContaining('Letztes gelungenes Backup: 11.1.2026'),
      findsOneWidget,
    );
    expect(find.textContaining('Prüfen Sie den Zeitplan'), findsOneWidget);
    expect(find.textContaining('Sehen Sie im Protokoll'), findsOneWidget);
    final recover = find.text('So stellen Sie Stube wieder her');
    await tester.ensureVisible(recover);
    await tester.tap(recover);
    await tester.pumpAndSettle();
    expect(find.textContaining('Lassen Sie den alten Server'), findsOneWidget);
    expect(find.text('Anleitung ausblenden'), findsOneWidget);
  });

  for (final (language, expected) in [
    (StubeLanguage.german, 'Deine Apps konnten nicht geladen werden'),
    (StubeLanguage.germanFormal, 'Ihre Apps konnten nicht geladen werden'),
  ]) {
    testWidgets('apps_that_cannot_be_read_in_${language.name}', (tester) async {
      await open(
        tester,
        client: MockClient((_) async => throw http.ClientException('offline')),
        language: language,
      );
      expect(
        [
          for (final text in tester.widgetList<Text>(find.byType(Text)))
            text.data,
        ],
        [expected, 'Noch einmal versuchen'],
      );
    });
  }

  testWidgets('the_apps_are_loading_in_german', (tester) async {
    await open(
      tester,
      client: MockClient((_) => Completer<http.Response>().future),
      settled: false,
      language: StubeLanguage.german,
    );
    expect(find.text('Wird geladen'), findsOneWidget);
    expect(find.text('Loading'), findsNothing);
  });

  testWidgets('a_refused_list_of_apps_asks_in_german_to_sign_in', (
    tester,
  ) async {
    list.status = 403;
    await open(tester, language: StubeLanguage.german);
    expect(find.text('Das ist nicht erlaubt'), findsOneWidget);
    await tester.tap(find.text('Noch einmal anmelden'));
    await tester.pump();
    expect(signInAgain, 1);
  });
}
