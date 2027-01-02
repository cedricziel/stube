import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/device_zone.dart';
import 'package:general/home/home_parts.dart';
import 'package:general/modules/hosted_module_page.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/modules/native_module_page.dart';
import 'package:general/modules/native_modules.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart' show HostPageAssets;
import 'package:stube_ui/stube_ui.dart';
import 'package:webview_flutter/webview_flutter.dart' show WebViewPlatform;

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/household_server.dart';
import 'support/native_server.dart';
import 'support/refusing_client.dart';
import 'support/webview_platform.dart';

final _now = DateTime(2026, 3, 20, 9);
const _list = '0190a000-0000-7000-8000-00000000000a';
const _file = 'stube:files:file:0190a000-0000-7000-8000-000000000001';

void main() {
  late Phone phone;
  late HouseholdServer households;
  late NativeServer server;
  late RefusingClient client;
  late AccountSession session;
  late AccountSessions sessions;
  late HostPageAssets assets;
  Map<String, Object>? zone;
  late DateTime now;

  setUp(() async {
    now = _now;
    phone = await Phone.create();
    households = HouseholdServer();
    households.modules[homeId] = [
      navModule('files', 'Files', icon: 'folder', german: 'Dateien'),
      navModule('calendar', 'Calendar', icon: 'calendar', german: 'Kalender'),
      navModule('tasks', 'Tasks', icon: 'list', german: 'Aufgaben'),
    ];
    households.modules[cabinId] = [
      navModule('calendar', 'Calendar', icon: 'calendar'),
    ];
    server = NativeServer(households)..tripHits = [];
    client = RefusingClient(server);
    final signedIn = await signInTo(phone, client);
    session = signedIn.session;
    sessions = signedIn.sessions;
    WebViewPlatform.instance = HostWebViewPlatform();
    const host = '../../packages/stube_module/assets/host';
    assets = HostPageAssets(
      template: File('$host/host.html').readAsStringSync(),
      bridge: File('$host/host.js').readAsStringSync(),
    );
    zone = {'name': 'Europe/Berlin', 'offset': _now.timeZoneOffset.inSeconds};
    final messages = TestWidgetsFlutterBinding.instance.defaultBinaryMessenger
      ..setMockMethodCallHandler(deviceZoneChannel, (_) async => zone);
    addTearDown(
      () => messages.setMockMethodCallHandler(deviceZoneChannel, null),
    );
  });

  tearDown(() => phone.dispose());

  Future<void> open(
    WidgetTester tester, {
    Size size = const Size(390, 844),
    double textScale = 1,
    bool dark = false,
    StubeLanguage language = StubeLanguage.english,
  }) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: dark ? StubeTheme.dark() : StubeTheme.light(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(textScale)),
          child: StubeLanguageScope(language: language, child: child!),
        ),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: client,
          webSession: WebSessionCleanup(FakeCookieStore()),
          nativeModules: hubNativeModules,
          now: () => now,
          loadHostPage: () async => assets,
          openInBrowser: (_) async => true,
          onSignInAgain: () {},
          onSignedOut: (_, _) {},
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () =>
          find.byKey(const ValueKey('home-tile-search')).evaluate().isNotEmpty,
      what: 'Home',
    );
  }

  Future<void> waitFor(WidgetTester tester, Finder finder) => settleOrFail(
    tester,
    done: () => finder.evaluate().isNotEmpty,
    what: '$finder',
  );

  Future<void> resume(WidgetTester tester) async {
    for (final state in [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.paused,
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    await settle(tester);
  }

  // Made anew each time: a finder kept across tests holds on to elements that are gone.
  Finder list() => find.byKey(const ValueKey('home-today'));
  String openTab(WidgetTester tester) {
    final bar = tester.widget<NavigationBar>(find.byType(NavigationBar));
    return (bar.destinations[bar.selectedIndex] as NavigationDestination).label;
  }

  /// The rows of the list, name and line below, from top to bottom.
  List<String> rows(WidgetTester tester) => [
    for (final row in tester.widgetList<ListTile>(
      find.descendant(of: list(), matching: find.byType(ListTile)),
    ))
      '${(row.title! as Text).data}: '
          '${(row.subtitle! as Text).textSpan!.toPlainText()}',
  ];

  void fullDay() {
    server
      ..occurrences = [
        for (var hour = 10; hour < 15; hour++)
          _event('Event $hour', '$hour:00', '$hour:30'),
      ]
      ..dueTasks = [
        _task('Anyone', due: '2026-03-20'),
        _task('Mine', due: '2026-03-20', mine: true),
        _task('Late', due: '2026-03-18', mine: true),
      ];
  }

  testWidgets('today_lists_what_is_left_and_due', (tester) async {
    fullDay();
    await open(tester);
    await waitFor(tester, list());
    expect(rows(tester), [
      'Event 10: 10:00 AM',
      'Event 11: 11:00 AM',
      'Event 12: 12:00 PM',
      'Mine: Due today',
      'Late: Overdue \u00b7 Mar 18',
    ]);
    expect(find.text('2 more in Calendar'), findsOneWidget);
    expect(find.text('1 more in Tasks'), findsOneWidget);
    expect(find.text('Today: 5 events, 3 tasks due'), findsOneWidget);
    expect(
      tester.getTopLeft(list()).dy,
      greaterThan(
        tester.getBottomLeft(find.byKey(const ValueKey('home-tile-search'))).dy,
      ),
    );
  });

  testWidgets('today_is_in_german', (tester) async {
    server
      ..occurrences = [
        {
          ..._allDay('Robin'),
          'birthday': {'age': null},
        },
        {..._allDay(''), 'place': 'Rathaus'},
        {
          ..._event('Zug', '09:00', '18:45'),
          'start': '2026-03-19T20:00:00$_offset',
        },
      ]
      ..dueTasks = [_task('Altpapier', due: '2026-03-18')];
    await open(tester, language: StubeLanguage.german);
    await waitFor(tester, list());
    expect(rows(tester), [
      'Robin: Geburtstag',
      'Termin ohne Titel: Ganzt\u00e4gig \u00b7 Rathaus',
      'Zug: Bis 18:45',
      'Altpapier: \u00dcberf\u00e4llig \u00b7 18. M\u00e4rz '
          '\u00b7 niemand eingetragen',
    ]);
    expect(
      find.text('Heute: 3 Termine, 1 Aufgabe \u00fcberf\u00e4llig'),
      findsOneWidget,
    );
  });

  testWidgets('an_event_opens_its_short_view_and_a_task_its_list', (
    tester,
  ) async {
    fullDay();
    await open(tester);
    await waitFor(tester, list());
    await tester.tap(find.text('Event 11'));
    await settle(tester, done: () => openTab(tester) == 'Calendar');
    expect(openTab(tester), 'Calendar');
    await waitFor(tester, find.byType(HostedModulePage));
    expect(
      tester
          .widget<HostedModulePage>(find.byType(HostedModulePage))
          .mount
          .route,
      '/event/0190a000-0000-7000-8000-000000000002?day=2026-03-20',
    );

    await tester.tap(find.text('Home').last);
    await waitFor(tester, list());
    await tester.ensureVisible(find.text('Mine'));
    await tester.pump();
    await tester.tap(find.text('Mine'));
    await waitFor(tester, find.byType(NativeModulePage));
    expect(
      tester
          .widget<NativeModulePage>(find.byType(NativeModulePage))
          .mount
          .pendingPath,
      startsWith('/lists/stube:tasks:list:$_list?task='),
    );
  });

  testWidgets('the_line_leads_to_the_list', (tester) async {
    final semantics = tester.ensureSemantics();
    fullDay();
    await open(tester, size: const Size(320, 560));
    await waitFor(tester, list());
    final line = find.text('Today: 5 events, 3 tasks due');
    expect(
      tester.getSemantics(line),
      matchesSemantics(
        label: 'Today: 5 events, 3 tasks due',
        isButton: true,
        hasTapAction: true,
        hasFocusAction: true,
        isFocusable: true,
        isEnabled: true,
        hasEnabledState: true,
      ),
    );
    final before = tester.getTopLeft(list()).dy;
    await tester.tap(line);
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(list()).dy, lessThan(before));
    await expectLater(tester, meetsGuideline(androidTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    semantics.dispose();
  });

  testWidgets('more_than_nine_are_not_counted', (tester) async {
    server.occurrences = [
      for (var n = 0; n < 12; n++) _event('Event $n', '10:00', '11:00'),
    ];
    await open(tester);
    await waitFor(tester, find.text('Today: 9+ events'));
    expect(find.text('7 more in Calendar'), findsOneWidget);
  });

  testWidgets('an_older_server_shows_the_appointments_alone', (tester) async {
    for (final status in [404, 403, 500]) {
      fullDay();
      server.dueTasksStatus = status;
      await open(tester);
      await waitFor(tester, list());
      expect(rows(tester), hasLength(5), reason: '$status');
      expect(find.text('Today: 5 events'), findsOneWidget);
      expect(find.byType(SnackBar), findsNothing);
      expect(find.byType(StubeStaleNotice), findsNothing);
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('a_changed_zone_is_used', (tester) async {
    fullDay();
    await open(tester);
    await waitFor(tester, list());
    final first = server.todayReads.firstWhere(
      (read) => read.path.contains('calendar'),
    );
    expect(first.queryParameters['time_zone'], 'Europe/Berlin');
    expect(first.queryParameters['from'], '2026-03-20');
    server.todayReads.clear();

    // Where it is a day later already.
    final far = _now.timeZoneOffset + const Duration(hours: 16);
    zone = {'name': 'Pacific/Kiritimati', 'offset': far.inSeconds};
    await resume(tester);
    await settle(tester, done: () => server.todayReads.length == 2);
    expect(server.todayReads, hasLength(2), reason: 'one read per return');
    for (final read in server.todayReads) {
      final asked = read.queryParameters;
      if (read.path.contains('calendar')) {
        expect(asked['time_zone'], 'Pacific/Kiritimati');
        expect(asked['from'], '2026-03-21');
      } else {
        expect(asked['by'], '2026-03-21');
      }
    }
  });

  testWidgets('a_page_left_open_shows_the_next_day', (tester) async {
    fullDay();
    await open(tester);
    await waitFor(tester, list());
    server.todayReads.clear();

    now = _now.add(const Duration(hours: 14));
    await tester.pump(const Duration(minutes: 1));
    await settle(tester);
    expect(server.todayReads, isEmpty, reason: 'still the same day');

    // In the background nothing is read.
    for (final state in [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
    ]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    now = _now.add(const Duration(hours: 24));
    await tester.pump(const Duration(minutes: 5));
    await settle(tester);
    expect(server.todayReads, isEmpty);
    await resume(tester);
    await settle(tester, done: () => server.todayReads.length == 2);
    expect(server.todayReads, hasLength(2));
    server.todayReads.clear();

    now = _now.add(const Duration(hours: 48));
    await tester.pump(const Duration(minutes: 1));
    await settle(tester, done: () => server.todayReads.length == 2);
    await tester.pump(const Duration(minutes: 1));
    await settle(tester);
    expect(server.todayReads, hasLength(2));
    for (final read in server.todayReads) {
      expect(
        read.queryParameters[read.path.contains('calendar') ? 'from' : 'by'],
        '2026-03-22',
      );
    }
    expect(find.textContaining('March 22'), findsOneWidget);
  });

  testWidgets('without_a_zone_only_the_appointments_are_missing', (
    tester,
  ) async {
    fullDay();
    zone = null;
    await open(tester);
    await waitFor(tester, list());
    expect(rows(tester), hasLength(3));
    expect(find.text('Today: 3 tasks due'), findsOneWidget);
    expect(server.todayReads.single.path, '/api/tasks/v1/chores/due');
  });

  for (final scale in [1.0, 2.0]) {
    testWidgets('nothing_moves_when_today_fills_in ($scale)', (tester) async {
      fullDay();
      server.tripHits = [_hit()];
      final held = server.holdToday = Completer<void>();
      await open(
        tester,
        size: const Size(320, 640),
        textScale: scale,
        language: StubeLanguage.german,
      );
      await settle(tester, done: () => server.browses.isNotEmpty);
      await tester.pump(HomeParts.hold);
      await waitFor(tester, find.text('Lease.pdf'));
      final search = find.byKey(const ValueKey('home-tile-search'));
      final before = (tester.getRect(search), _rect(tester, 'Lease.pdf'));
      expect(list(), findsNothing);

      held.complete();
      server.holdToday = null;
      await waitFor(tester, list());
      expect((tester.getRect(search), _rect(tester, 'Lease.pdf')), before);
      expect(
        tester.getTopLeft(list()).dy,
        greaterThan(_rect(tester, 'Lease.pdf').bottom),
      );
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('today_comes_before_the_files_when_it_answers_in_time', (
    tester,
  ) async {
    fullDay();
    server.tripHits = [_hit()];
    await open(tester);
    await waitFor(tester, find.text('Lease.pdf'));
    expect(
      tester.getBottomLeft(list()).dy,
      lessThan(_rect(tester, 'Lease.pdf').top),
    );
  });

  testWidgets('with_nothing_on_neither_list_nor_line_shows', (tester) async {
    await open(tester);
    await settle(tester, done: () => server.todayReads.length == 2);
    await settle(tester);
    expect(list(), findsNothing);
    expect(find.textContaining('Today:').hitTestable(), findsNothing);
  });

  testWidgets('a_pull_reads_today_again', (tester) async {
    fullDay();
    await open(tester);
    await waitFor(tester, list());
    server
      ..occurrences = []
      ..dueTasks = [_task('New', due: '2026-03-20', mine: true)];
    await tester.fling(
      find.textContaining('Good morning'),
      const Offset(0, 400),
      1200,
    );
    await tester.pump();
    await waitFor(tester, find.text('New'));
    expect(rows(tester), ['New: Due today']);
  });

  testWidgets('a_refused_sign_in_keeps_today', (tester) async {
    fullDay();
    await open(tester);
    await waitFor(tester, list());
    client.refuses = (path) => path.startsWith('/api/');
    await resume(tester);
    // Each refused read renews the token over real files and asks once more.
    final waited = Stopwatch()..start();
    while (find.byType(StubeStaleNotice).evaluate().isEmpty &&
        waited.elapsed < const Duration(seconds: 20)) {
      await tester.pump(const Duration(milliseconds: 500));
      await settle(tester);
    }
    expect(find.byType(StubeStaleNotice), findsOneWidget);
    expect(rows(tester), hasLength(5));
  });

  testWidgets('a_household_switch_drops_today', (tester) async {
    fullDay();
    final held = server.holdToday = Completer<void>();
    await open(tester);
    await waitFor(tester, find.byTooltip('Switch household'));
    await tester.tap(find.byTooltip('Switch household'));
    await settle(tester);
    server
      ..occurrences = [_event('At the cabin', '10:00', '11:00')]
      ..holdToday = null;
    await tester.tap(find.text('Cabin').last);
    await waitFor(tester, find.text('At the cabin'));
    held.complete();
    await settle(tester);
    expect(rows(tester), ['At the cabin: 10:00 AM']);
  });

  for (final (name, size, scale, dark) in [
    ('small', const Size(320, 640), 2.0, false),
    ('small dark', const Size(320, 640), 1.0, true),
    ('large', const Size(834, 1194), 1.0, true),
    ('large text', const Size(834, 1194), 2.0, false),
  ]) {
    testWidgets('today_fits_small_wide_large_and_dark ($name)', (tester) async {
      fullDay();
      server.dueTasks.first['title'] =
          'Donaudampfschifffahrtsgesellschaft anrufen und nachfragen';
      await open(
        tester,
        size: size,
        textScale: scale,
        dark: dark,
        language: StubeLanguage.germanFormal,
      );
      await waitFor(tester, list());
      await tester.ensureVisible(find.text('Noch 1 in Aufgaben'));
      await tester.pump();
      expect(find.text('Noch 1 in Aufgaben').hitTestable(), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  }
}

Rect _rect(WidgetTester tester, String text) => tester.getRect(find.text(text));

/// The offset of this computer, whose clock the shell is given.
String get _offset {
  final by = _now.timeZoneOffset;
  String two(int value) => value.abs().toString().padLeft(2, '0');
  return '${by.isNegative ? '-' : '+'}${two(by.inHours)}:'
      '${two(by.inMinutes.remainder(60))}';
}

Map<String, Object?> _allDay(String title) => {
  'id': 'stube:calendar:event:0190a000-0000-7000-8000-000000000002',
  'calendar': 'stube:calendar:calendar:0190a000-0000-7000-8000-000000000003',
  'title': title,
  'place': null,
  'start': '2026-03-20',
  'end': '2026-03-21',
  'all_day': true,
  'changed': false,
  'etag': 'e',
  'first': true,
  'recurrence_id': null,
  'repeats': false,
  'too_often': false,
};

Map<String, Object?> _event(String title, String start, String end) => {
  ..._allDay(title),
  'start': '2026-03-20T$start:00$_offset',
  'end': '2026-03-20T$end:00$_offset',
  'all_day': false,
};

Map<String, Object?> _task(
  String title, {
  required String due,
  bool mine = false,
}) => {
  'id': '0190a000-0000-7000-8000-00000000000b',
  'list_id': _list,
  'list_name': 'Flat',
  'title': title,
  'due_on': due,
  'assignee': mine ? subject : null,
  'revision': 1,
};

Map<String, Object> _hit() => {
  'id': _file,
  'type': 'files/file',
  'title': 'Lease.pdf',
  'subtitle': 'Home \u203a Contracts',
  'icon': 'file-text',
  'updated_at': _now.toUtc().toIso8601String(),
  'deep_link': '/files/file/$_file',
  'snippet': '',
  'score': 0.0,
};
