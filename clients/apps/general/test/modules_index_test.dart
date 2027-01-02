import 'dart:async';

import 'package:flutter/gestures.dart' show kSecondaryButton;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules_index.dart';
import 'package:general/private_link.dart';
import 'package:general/shared_link.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/fixture.dart' show platform;

final _origin = Uri.parse('https://home.example.org');

ModuleItem _module(
  String id, {
  String version = '1.0.0',
  bool enabled = true,
  String? name,
  String icon = 'folder',
  bool nav = true,
  List<String> protocols = const [],
}) => ModuleItem(
  enabled: enabled,
  id: id,
  name: nav ? name : null,
  protocols: protocols,
  surface: enabled && nav && name != null
      ? <String, Object?>{
          'nav': <String, Object?>{'name': name, 'icon': icon},
        }
      : null,
  version: version,
);

Future<void> _pump(
  WidgetTester tester, {
  required List<ModuleItem> modules,
  bool Function(ModuleItem)? opensInHub,
  ValueChanged<ModuleItem>? openInHub,
  Uri? origin,
  ModuleBrowserLauncher? launch,
  Future<void> Function(ModuleItem)? turnOn,
  bool dark = false,
  double textScale = 1,
  StubeLanguage language = StubeLanguage.english,
}) => tester.pumpWidget(
  MaterialApp(
    theme: dark ? StubeTheme.dark() : StubeTheme.light(),
    builder: (context, child) => MediaQuery(
      data: MediaQuery.of(context)
          .copyWith(textScaler: TextScaler.linear(textScale)),
      child: StubeLanguageScope(
        language: language,
        child: StubeTranslated(child: child!),
      ),
    ),
    home: Scaffold(
      body: ModulesIndex(
        modules: modules,
        serverOrigin: origin ?? _origin,
        opensInHub: opensInHub ?? (_) => false,
        openInHub: openInHub,
        openInBrowser: launch ?? (url) async => true,
        turnOn: turnOn,
      ),
    ),
  ),
);

Finder _openButton(String module) =>
    find.bySemanticsLabel('Open $module in browser');

/// Opens the menu of [app] and chooses [action] in it.
Future<void> _choose(WidgetTester tester, String app, String action) async {
  await tester.tap(find.byTooltip('Actions for $app'));
  await tester.pumpAndSettle();
  await tester.tap(find.text(action));
  await tester.pumpAndSettle();
}

Finder _turnOn(String module) => find.bySemanticsLabel('Turn on $module');

void main() {
  testWidgets('a_manager_turns_an_off_module_on', (tester) async {
    final asked = <String>[];
    final answer = Completer<void>();
    await _pump(
      tester,
      modules: [_module('calendar', name: 'Calendar', enabled: false)],
      turnOn: (module) {
        asked.add(module.id);
        return answer.future;
      },
    );
    expect(find.text('No modules are turned on'), findsNothing);
    expect(find.text('Calendar'), findsOneWidget);
    expect(find.byTooltip('Actions for Calendar'), findsNothing);

    await tester.tap(_turnOn('Calendar'));
    await tester.pump();
    await tester.tap(_turnOn('Calendar'), warnIfMissed: false);
    await tester.pump();
    expect(asked, ['calendar'], reason: 'one write while it is in flight');

    answer.complete();
    await tester.pumpAndSettle();
    expect(find.textContaining("couldn't"), findsNothing);
  });

  testWidgets('the_list_of_apps_is_in_german', (tester) async {
    await _pump(
      tester,
      language: StubeLanguage.german,
      modules: const [
        ModuleItem(
          enabled: true,
          id: 'files',
          protocols: [],
          surface: {
            'nav': {
              'name': 'Files',
              'icon': 'folder',
              'names': {'de': 'Dateien'},
            },
          },
          version: '1.0',
        ),
        ModuleItem(
          enabled: false,
          id: 'calendar',
          name: 'Calendar',
          names: {'de': 'Kalender'},
          protocols: ['caldav'],
          version: '1.0',
        ),
      ],
      launch: (_) async => false,
      turnOn: (_) async =>
          throw const StubeProblem(type: 'x', title: 'Denied', status: 403),
    );
    await tester.tap(find.text('Dateien'));
    await tester.pump();
    await tester.tap(find.text('Einschalten'));
    await tester.pump();

    expect(
      [
        for (final text in tester.widgetList<Text>(find.byType(Text)))
          text.data,
      ],
      unorderedEquals([
        'Apps filtern',
        'Dateien',
        'Öffnet im Browser',
        'Die App Dateien konnte nicht im Browser geöffnet werden.',
        'Noch einmal versuchen',
        'Kalender',
        'In diesem Haushalt ausgeschaltet',
        'Einschalten',
        'Du kannst Kalender nicht einschalten. Bitte die Haushaltsleitung '
            'oder einen Admin darum.',
      ]),
    );
    expect(find.bySemanticsLabel('Kalender einschalten'), findsOneWidget);
  });

  testWidgets('a_switched_off_module_is_called_by_its_own_name', (
    tester,
  ) async {
    await _pump(
      tester,
      modules: [_module('music', name: 'Records', enabled: false)],
      turnOn: (module) async {},
    );

    expect(find.text('Records'), findsOneWidget);
    expect(_turnOn('Records'), findsOneWidget);
    expect(find.text('Music'), findsNothing);
  });

  testWidgets('an_off_module_without_anything_to_use_is_not_offered', (
    tester,
  ) async {
    ModuleItem nameless(String id, {List<String> protocols = const []}) =>
        ModuleItem(
          enabled: false,
          id: id,
          protocols: protocols,
          version: '1.0',
        );
    await _pump(
      tester,
      modules: [
        nameless('unfinished'),
        nameless('sync', protocols: ['webdav']),
      ],
      turnOn: (module) async {},
    );

    expect(find.text('Unfinished'), findsNothing);
    expect(_turnOn('Sync'), findsOneWidget);
  });

  testWidgets('a_refused_turn_on_is_explained', (tester) async {
    var status = 403;
    await _pump(
      tester,
      modules: [_module('calendar', name: 'Calendar', enabled: false)],
      turnOn: (_) async => throw StubeProblem(
        type: status == 403
            ? 'urn:stube:problem:forbidden'
            : 'urn:stube:problem:unavailable',
        title: 'No',
        status: status,
      ),
    );
    await tester.tap(_turnOn('Calendar'));
    await tester.pumpAndSettle();
    expect(
      find.text("You can't turn Calendar on. Ask a household owner or admin."),
      findsOneWidget,
    );

    status = 409;
    await tester.tap(_turnOn('Calendar'));
    await tester.pumpAndSettle();
    expect(
      find.text(
        "Calendar's data is still being deleted. Turn it on when that has "
        'finished.',
      ),
      findsOneWidget,
    );

    status = 503;
    await tester.tap(_turnOn('Calendar'));
    await tester.pumpAndSettle();
    expect(
      find.text("Calendar couldn't be turned on. Try again."),
      findsOneWidget,
    );
  });

  testWidgets('filter_modules_by_name_or_id_and_clear', (tester) async {
    await _pump(
      tester,
      modules: [
        _module('music', name: 'Records'),
        _module('files', name: 'Files'),
        _module('musicbox', enabled: false),
      ],
      launch: (_) async => fail('Filtering opened a browser'),
    );
    final field = find.byType(TextField);
    await tester.enterText(field, '  COrD ');
    await tester.pump();
    expect(find.text('Records'), findsOneWidget);
    expect(find.text('Files'), findsNothing);
    await tester.enterText(field, 'MUSIC');
    await tester.pump();
    expect(find.text('Records'), findsOneWidget);
    expect(find.text('musicbox'), findsNothing);
    await tester.tap(find.byTooltip('Clear module filter'));
    await tester.pump();
    expect(find.text('Files'), findsOneWidget);
    expect(find.text('Records'), findsOneWidget);
  });

  testWidgets('escape_from_module_action_restores_list_and_keeps_focus', (
    tester,
  ) async {
    await _pump(
      tester,
      modules: [
        _module('files', name: 'Files'),
        _module('music', name: 'Music'),
        _module('notes', enabled: false),
      ],
      launch: (_) async => fail('Escape opened a browser'),
    );
    await tester.enterText(find.byType(TextField), 'music');
    await tester.pumpAndSettle();
    final copy = find.descendant(
      of: find.byTooltip('Actions for Music'),
      matching: find.byType(StubeIcon),
    );
    final button = Focus.of(tester.element(copy));
    button.requestFocus();
    await tester.pumpAndSettle();
    expect(button.hasPrimaryFocus, isTrue);
    expect(find.text('Files'), findsNothing);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Files'), findsOneWidget);
    expect(find.text('notes'), findsNothing);
    expect(find.byTooltip('Clear module filter'), findsNothing);
    expect(Focus.of(tester.element(copy)).hasPrimaryFocus, isTrue);
  });

  testWidgets('filter_modules_tracks_refresh_and_escape', (tester) async {
    final files = _module('files', name: 'Files');
    await _pump(
      tester,
      modules: [
        files,
        _module('music', name: 'Music'),
      ],
    );
    await tester.enterText(find.byType(TextField), 'music');
    await tester.pump();
    await _pump(tester, modules: [files]);
    expect(find.text('No matching modules'), findsOneWidget);
    expect(find.byTooltip('Actions for Music'), findsNothing);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pump();
    expect(find.text('Files'), findsOneWidget);
    expect(find.text('No matching modules'), findsNothing);
  });

  testWidgets('share_app_address_once_and_retry_after_refusal', (tester) async {
    const channel = MethodChannel('dev.fluttercommunity.plus/share');
    var mounting = true;
    final messenger = tester.binding.defaultBinaryMessenger;
    final calls = <MethodCall>[];
    final result = Completer<String>();
    final clipboard = <String>[];
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      // Flutter checks paste availability when the filter mounts.
      if (mounting && call.method == 'Clipboard.hasStrings') {
        return {'value': false};
      }
      if (call.method.startsWith('Clipboard.')) clipboard.add(call.method);
      return null;
    });
    messenger.setMockMethodCallHandler(channel, (call) async {
      calls.add(call);
      if (calls.length == 1) return result.future;
      return '';
    });
    addTearDown(() {
      messenger.setMockMethodCallHandler(channel, null);
      messenger.setMockMethodCallHandler(SystemChannels.platform, null);
    });
    await _pump(
      tester,
      origin: Uri.parse(
        'https://user:pass@home.example.org:8443/path?q=secret#fragment',
      ),
      modules: [
        _module('music', name: 'Music'),
        _module('files', name: 'Files'),
      ],
      launch: (_) async => fail('Share must not open the browser'),
    );
    mounting = false;
    final rect = tester.getRect(
      find.ancestor(
        of: find.byTooltip('Actions for Music'),
        matching: find.byType(PopupMenuButton<VoidCallback>),
      ),
    );
    await _choose(tester, 'Music', 'Share link');
    await _choose(tester, 'Files', 'Share link');
    expect(calls.single.method, 'share');
    expect(calls.single.arguments, {
      'text': 'https://home.example.org:8443/app/music',
      'originX': rect.left,
      'originY': rect.top,
      'originWidth': rect.width,
      'originHeight': rect.height,
    });
    result.completeError(PlatformException(code: 'denied'));
    await tester.pumpAndSettle();
    final error = find.text("Couldn't open the share sheet. Try again.");
    expect(error, findsOneWidget);
    await _choose(tester, 'Music', 'Share link');
    expect(calls, hasLength(2));
    expect(error, findsNothing);
    expect(clipboard, isEmpty);
    expect(find.byType(SnackBar), findsNothing);
  });

  testWidgets('copy_shortcut_retries_and_round_trips', (tester) async {
    platform(TargetPlatform.iOS);
    final calls = <MethodCall>[];
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method.startsWith('Clipboard.')) {
        calls.add(call);
        if (calls.length == 1) throw PlatformException(code: 'denied');
      }
      return null;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
    );
    await _pump(
      tester,
      origin: Uri.parse(
        'https://user:pass@home.example.org:8443/path?q=secret#fragment',
      ),
      modules: [_module('photos', name: 'Photos')],
      launch: (_) async => fail('Copy must not open the browser'),
      textScale: 2,
    );
    expect(calls, isEmpty);
    await _choose(tester, 'Photos', 'Copy shortcut link');
    expect(find.text("Couldn't copy the shortcut link."), findsOneWidget);
    await tester.pump(const Duration(seconds: 10));
    await tester.pumpAndSettle();
    await _choose(tester, 'Photos', 'Copy shortcut link');
    expect(find.text('Shortcut link copied'), findsOneWidget);
    expect(calls, hasLength(2));
    for (final call in calls) {
      expect(call.method, 'Clipboard.setData');
      expect(
        PrivateLink.webUrlFromSystem(
          (call.arguments as Map<Object?, Object?>)['text'] as String,
        ),
        'https://home.example.org:8443/app/photos',
      );
    }
  });

  testWidgets('shortcut_requires_an_eligible_tab', (tester) async {
    platform(TargetPlatform.iOS);
    await _pump(
      tester,
      modules: [
        _module('photos', name: 'Photos', enabled: false),
        _module('notes', nav: false),
        _module('../files', name: 'Invalid'),
      ],
    );
    expect(find.byTooltip('Actions for Invalid'), findsNothing);
    await tester.tap(find.byTooltip('Actions for notes'));
    await tester.pumpAndSettle();
    expect(find.text('Copy link'), findsOneWidget);
    expect(find.text('Copy shortcut link'), findsNothing);
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();
    await _pump(
      tester,
      modules: [_module('photos', name: 'Photos')],
      origin: Uri.parse('https://${'a' * 2048}.example.org'),
    );
    await tester.tap(find.byTooltip('Actions for Photos'));
    await tester.pumpAndSettle();
    expect(find.text('Copy link'), findsOneWidget);
    expect(find.text('Copy shortcut link'), findsNothing);
  });

  testWidgets('android_shortcut_round_trips_into_review', (tester) async {
    platform(TargetPlatform.android);
    final calls = <MethodCall>[];
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method.startsWith('Clipboard.')) calls.add(call);
      return null;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
    );
    await _pump(
      tester,
      modules: [_module('notes', name: 'Notes')],
      launch: (_) async => fail('Copy must not launch Notes'),
    );
    expect(calls, isEmpty);
    await _choose(tester, 'Notes', 'Copy shortcut link');
    expect(calls.single.method, 'Clipboard.setData');
    final args = calls.single.arguments as Map<Object?, Object?>;
    final inbox = SharedLinkInbox();
    addTearDown(inbox.dispose);
    inbox.offer(args['text'] as String);
    expect(inbox.take(), 'https://home.example.org/app/notes');
    expect(inbox.take(), isNull);
  });

  testWidgets('desktop_keeps_the_web_address_only', (tester) async {
    platform(TargetPlatform.linux);
    await _pump(tester, modules: [_module('photos', name: 'Photos')]);
    await tester.tap(find.byTooltip('Actions for Photos'));
    await tester.pumpAndSettle();
    expect(find.text('Copy link'), findsOneWidget);
    expect(find.text('Copy shortcut link'), findsNothing);
  });

  testWidgets('copy_module_address_retries_only_the_displayed_link', (
    tester,
  ) async {
    final calls = <MethodCall>[];
    var mounting = true;
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      // Flutter checks paste availability when the filter mounts.
      if (mounting && call.method == 'Clipboard.hasStrings') {
        return {'value': false};
      }
      if (call.method.startsWith('Clipboard.')) {
        calls.add(call);
        if (calls.length == 1) throw PlatformException(code: 'denied');
      }
      return null;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
    );
    await _pump(
      tester,
      origin: Uri.parse(
        'https://user:pass@home.example.org:8443/path?q=secret#fragment',
      ),
      modules: [
        _module('music', name: 'Music'),
        _module('files', name: 'Files'),
      ],
      launch: (_) async => fail('Copy must not open the browser'),
    );
    mounting = false;
    expect(calls, isEmpty);
    await _choose(tester, 'Music', 'Copy link');
    expect(find.text("Couldn't copy the app address."), findsOneWidget);
    await tester.pump(const Duration(seconds: 10));
    await tester.pumpAndSettle();
    await _choose(tester, 'Music', 'Copy link');
    expect(find.text('App address copied'), findsOneWidget);
    expect(calls, hasLength(2));
    for (final call in calls) {
      expect(call.method, 'Clipboard.setData');
      expect(call.arguments, {
        'text': 'https://home.example.org:8443/app/music',
      });
    }
  });

  testWidgets('a_tap_opens_the_app_in_hub_where_hub_has_it', (tester) async {
    final shown = <String>[];
    final opened = <Uri>[];
    await _pump(
      tester,
      modules: [
        _module('photos', version: '0.4.2', name: 'Photos', icon: 'photos'),
        _module('recipes', version: '1.2.0', name: 'Recipes'),
        _module('notes', nav: false),
      ],
      opensInHub: (module) => module.id != 'recipes',
      openInHub: (module) => shown.add(module.id),
      launch: (url) async {
        opened.add(url);
        return true;
      },
    );
    // Only what a person can use: no version, no address and no way the app runs.
    expect(
      [
        for (final text in tester.widgetList<Text>(
          find.descendant(
            of: find.byType(ListTile),
            matching: find.byType(Text),
          ),
        ))
          text.data,
      ],
      ['notes', 'Opens in browser', 'Photos', 'Recipes', 'Opens in browser'],
    );

    await tester.tap(find.text('Photos'));
    await tester.pumpAndSettle();
    expect(shown, ['photos']);
    expect(opened, isEmpty);

    await tester.tap(find.text('Recipes'));
    await tester.tap(find.text('notes'));
    await tester.pumpAndSettle();
    expect(shown, ['photos']);
    expect(opened.map((url) => url.path), ['/app/recipes', '/app/notes']);

    await _choose(tester, 'Photos', 'Open in browser');
    expect(opened.last.path, '/app/photos');
  });

  testWidgets('a_right_click_offers_the_same_menu', (tester) async {
    await _pump(tester, modules: [_module('files', name: 'Files')]);
    await tester.tapAt(
      tester.getCenter(find.text('Files')),
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    for (final action in ['Open in browser', 'Copy link', 'Share link']) {
      expect(find.text(action), findsOneWidget);
    }
  });

  testWidgets('protocol_modules_have_distinct_icons', (tester) async {
    await _pump(
      tester,
      modules: [
        _module('calendar', protocols: ['caldav']),
        _module('contacts', protocols: ['carddav']),
      ],
    );
    final names = tester
        .widgetList<StubeIcon>(find.byType(StubeIcon))
        .map((icon) => icon.name);
    expect(names.where((name) => name != 'more'), ['calendar', 'contacts']);
    expect({
      for (final name in names)
        if (name != 'more') StubeIcon.sourceOf(name),
      StubeIcon.sourceOf(StubeIcon.fallback),
    }, hasLength(3));
  });

  testWidgets('a_module_without_a_nav_entry_is_listed_by_its_id', (
    tester,
  ) async {
    await _pump(tester, modules: [_module('notes', nav: false)]);

    expect(find.text('notes'), findsOneWidget);
    expect(
      find.byWidgetPredicate(
        (w) => w is StubeIcon && w.name == StubeIcon.fallback,
      ),
      findsOneWidget,
    );
  });

  testWidgets(
    'open_in_browser_opens_the_same_origin_app_url_without_credentials',
    (tester) async {
      final opened = <Uri>[];
      await _pump(
        tester,
        // Whatever the server entry carried, only scheme, host and port are kept.
        origin: Uri.parse('https://user:secret@home.example.org:8443/x?t=1#f'),
        modules: [_module('files', name: 'Files')],
        launch: (url) async {
          opened.add(url);
          return true;
        },
      );

      await tester.tap(find.text('Files'));
      await tester.pump();

      expect(opened, [Uri.parse('https://home.example.org:8443/app/files')]);
      final url = opened.single;
      expect(url.userInfo, isEmpty);
      expect(url.hasQuery, isFalse);
      expect(url.hasFragment, isFalse);
      expect(find.text('Try again'), findsNothing);
    },
  );

  testWidgets('a_failed_open_says_so_and_try_again_repeats_it', (tester) async {
    final semantics = tester.ensureSemantics();
    var attempts = 0;
    await _pump(
      tester,
      modules: [_module('files', name: 'Files')],
      launch: (url) async => ++attempts > 1,
    );

    await tester.tap(find.text('Files'));
    await tester.pump();

    expect(attempts, 1);
    expect(find.text("Files couldn't be opened in the browser."), findsOne);
    expect(
      tester.getSemantics(
        find.text("Files couldn't be opened in the browser."),
      ),
      matchesSemantics(
        label: "Files couldn't be opened in the browser.",
        isLiveRegion: true,
      ),
    );
    expect(
      tester.getSemantics(find.widgetWithText(TextButton, 'Try again')),
      matchesSemantics(
        label: 'Try again with Files',
        isButton: true,
        isFocusable: true,
        hasEnabledState: true,
        isEnabled: true,
        hasTapAction: true,
        hasFocusAction: true,
      ),
    );

    await tester.tap(find.bySemanticsLabel('Try again with Files'));
    await tester.pump();

    expect(attempts, 2);
    expect(find.textContaining("couldn't be opened"), findsNothing);
    expect(find.text('Try again'), findsNothing);
    semantics.dispose();
  });

  testWidgets('a_launcher_that_throws_is_a_failed_open', (tester) async {
    await _pump(
      tester,
      modules: [_module('files', name: 'Files')],
      launch: (url) async => throw PlatformException(code: 'no_browser'),
    );

    await tester.tap(find.text('Files'));
    await tester.pump();

    expect(find.text("Files couldn't be opened in the browser."), findsOne);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the_button_is_disabled_while_the_browser_opens', (tester) async {
    var attempts = 0;
    await _pump(
      tester,
      modules: [_module('files', name: 'Files')],
      launch: (url) {
        attempts++;
        return Future<bool>.delayed(const Duration(seconds: 1), () => true);
      },
    );

    await tester.tap(find.text('Files'));
    await tester.pump();
    await tester.tap(find.text('Files'), warnIfMissed: false);
    await tester.pump(const Duration(seconds: 2));

    expect(attempts, 1);
  });

  testWidgets('a_disabled_module_is_not_listed_and_has_no_link', (
    tester,
  ) async {
    final opened = <Uri>[];
    await _pump(
      tester,
      modules: [
        _module('files', name: 'Files'),
        _module('music', name: 'Music', enabled: false),
      ],
      launch: (url) async {
        opened.add(url);
        return true;
      },
    );

    expect(find.text('Files'), findsOneWidget);
    expect(find.text('Music'), findsNothing);
    expect(find.textContaining('/app/music'), findsNothing);
    expect(find.byTooltip('Actions for Files'), findsOneWidget);
    expect(find.byTooltip('Actions for Music'), findsNothing);
    expect(opened, isEmpty);
  });

  group('an_origin_or_module_id_that_cannot_be_linked_offers_no_open', () {
    for (final id in ['Files', 'files/../admin', '..', 'files?x=1', '', '-x']) {
      testWidgets('module_id_${id.isEmpty ? 'empty' : id}', (tester) async {
        await _pump(tester, modules: [_module(id, name: 'Files')]);

        expect(find.text('Files'), findsOneWidget);
        expect(find.textContaining('/app/'), findsNothing);
        expect(find.text('Opens in browser'), findsNothing);
        expect(find.byTooltip('Actions for Files'), findsNothing);
        expect(tester.widget<ListTile>(find.byType(ListTile)).onTap, isNull);
      });
    }

    for (final origin in [
      'ftp://home.example.org',
      'javascript:alert(1)',
      'https:///nohost',
      '/relative',
    ]) {
      testWidgets('origin_$origin', (tester) async {
        await _pump(
          tester,
          origin: Uri.parse(origin),
          modules: [_module('files', name: 'Files')],
        );

        expect(find.text('Files'), findsOneWidget);
        expect(find.textContaining('/app/'), findsNothing);
        expect(find.text('Opens in browser'), findsNothing);
        expect(find.byTooltip('Actions for Files'), findsNothing);
        expect(tester.widget<ListTile>(find.byType(ListTile)).onTap, isNull);
      });
    }
  });

  testWidgets('an_empty_index_says_so', (tester) async {
    await _pump(tester, modules: [_module('music', enabled: false)]);

    expect(find.text('No modules are turned on'), findsOneWidget);
  });

  for (final dark in [false, true]) {
    testWidgets('large_text_does_not_overflow_${dark ? 'dark' : 'light'}', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await _pump(
        tester,
        dark: dark,
        textScale: 2,
        modules: [
          _module('files', name: 'Files', version: '12.34.56-beta.1'),
          _module('photos', name: 'Photos', icon: 'photos'),
        ],
        launch: (url) async => false,
      );
      await tester.tap(find.text('Files'));
      await tester.pump();

      expect(tester.takeException(), isNull);
    });
  }

  group('the_landing_of_a_browser_only_module', () {
    Future<void> pumpLanding(
      WidgetTester tester, {
      ModuleItem? module,
      String serverName = 'Home',
      Uri? origin,
      ModuleBrowserLauncher? launch,
      String path = '',
      bool dark = false,
      double textScale = 1,
      StubeLanguage language = StubeLanguage.english,
      Size size = const Size(390, 844),
    }) {
      tester.view.physicalSize = size;
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      return tester.pumpWidget(
        MaterialApp(
          theme: dark ? StubeTheme.dark() : StubeTheme.light(),
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(context)
                .copyWith(textScaler: TextScaler.linear(textScale)),
            child: StubeLanguageScope(
              language: language,
              child: StubeTranslated(child: child!),
            ),
          ),
          home: Scaffold(
            body: ModuleBrowserLanding(
              path: path,
              module: module ?? _module('files', name: 'Files'),
              serverName: serverName,
              serverOrigin: origin ?? _origin,
              openInBrowser: launch ?? (url) async => true,
            ),
          ),
        ),
      );
    }

    testWidgets('a_late_failure_never_marks_a_newer_link', (tester) async {
      final first = Completer<bool>();
      Future<bool> launch(Uri url) => first.future;
      await pumpLanding(tester, launch: launch, path: '/album/a');
      await tester.tap(find.text('Open in browser'));
      await tester.pump();
      await pumpLanding(tester, launch: launch, path: '/album/b');
      first.complete(false);
      await tester.pumpAndSettle();
      expect(find.textContaining("couldn't be opened"), findsNothing);
      expect(
        tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
        isNotNull,
      );
    });

    testWidgets('landing_shows_module_server_and_primary_open', (tester) async {
      await pumpLanding(
        tester,
        module: _module('music', name: 'Music', icon: 'music'),
      );

      expect(find.text('Music'), findsOneWidget);
      expect(
        find.byWidgetPredicate((w) => w is StubeIcon && w.name == 'music'),
        findsOneWidget,
      );
      expect(find.text('Home'), findsOneWidget);
      expect(find.text('home.example.org'), findsOneWidget);
      expect(
        find.widgetWithText(FilledButton, 'Open in browser'),
        findsOneWidget,
        reason: 'the primary action, not a text link',
      );
      expect(_openButton('Music'), findsOneWidget);
    });

    testWidgets('landing_is_in_german_and_fits_with_large_text', (
      tester,
    ) async {
      await pumpLanding(
        tester,
        language: StubeLanguage.germanFormal,
        textScale: 2,
        size: const Size(320, 640),
      );
      expect(find.text('Öffnet sich in Ihrem Browser.'), findsOneWidget);
      expect(find.text('Im Browser öffnen'), findsOneWidget);
      expect(find.textContaining('Prüfen Sie dort'), findsOneWidget);
      expect(tester.takeException(), isNull);
    });

    testWidgets('landing_says_browser_sign_in_and_household_can_differ', (
      tester,
    ) async {
      await pumpLanding(tester);

      expect(
        find.textContaining('signs in on its own'),
        findsOneWidget,
        reason: 'the browser session is independent of Hub',
      );
      expect(find.textContaining('different household'), findsOneWidget);
    });

    testWidgets('landing_shows_no_version_mode_or_address', (tester) async {
      await pumpLanding(
        tester,
        module: _module('files', name: 'Files', version: '7.8.9'),
      );

      expect(find.textContaining('7.8.9'), findsNothing);
      expect(find.textContaining('Version'), findsNothing);
      expect(find.textContaining('Browser ·'), findsNothing);
      expect(find.text('https://home.example.org/app/files'), findsNothing);
      expect(find.textContaining('/app/'), findsNothing);
    });

    testWidgets('landing_names_only_what_it_was_given', (tester) async {
      await pumpLanding(tester, serverName: '');

      expect(find.text('home.example.org'), findsOneWidget);
      expect(find.textContaining('household'), findsOneWidget);
      expect(find.textContaining('Grandparents'), findsNothing);
    });

    testWidgets('landing_open_uses_the_same_url_as_the_row', (tester) async {
      final opened = <Uri>[];
      await pumpLanding(
        tester,
        origin: Uri.parse('https://user:secret@home.example.org:8443/x?t=1#f'),
        launch: (url) async {
          opened.add(url);
          return true;
        },
      );

      expect(find.text('home.example.org:8443'), findsOneWidget);
      await tester.tap(_openButton('Files'));
      await tester.pump();

      expect(opened, [Uri.parse('https://home.example.org:8443/app/files')]);
    });

    testWidgets('landing_open_failure_offers_try_again', (tester) async {
      var attempts = 0;
      await pumpLanding(tester, launch: (url) async => ++attempts > 1);

      await tester.tap(_openButton('Files'));
      await tester.pump();

      expect(find.text("Files couldn't be opened in the browser."), findsOne);
      await tester.tap(find.bySemanticsLabel('Try again with Files'));
      await tester.pump();

      expect(attempts, 2);
      expect(find.textContaining("couldn't be opened"), findsNothing);
    });

    testWidgets('landing_copies_and_shares_only_the_app_address', (
      tester,
    ) async {
      const channel = MethodChannel('dev.fluttercommunity.plus/share');
      final messenger = tester.binding.defaultBinaryMessenger;
      final calls = <MethodCall>[];
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method.startsWith('Clipboard.')) calls.add(call);
        return null;
      });
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call);
        return '';
      });
      addTearDown(() {
        messenger.setMockMethodCallHandler(channel, null);
        messenger.setMockMethodCallHandler(SystemChannels.platform, null);
      });
      await pumpLanding(
        tester,
        origin: Uri.parse(
          'https://user:pass@home.example.org:8443/path?q=secret#fragment',
        ),
        launch: (_) async => fail('Address actions must not open the browser'),
      );
      expect(calls, isEmpty);
      await tester.tap(find.byTooltip('Copy Files address'));
      await tester.pump();
      const address = 'https://home.example.org:8443/app/files';
      expect(calls.single.method, 'Clipboard.setData');
      expect(calls.single.arguments, {'text': address});
      await tester.tap(find.byTooltip('Share Files address'));
      await tester.pump();
      expect(calls, hasLength(2));
      expect(calls.last.method, 'share');
      expect((calls.last.arguments as Map)['text'], address);
    });

    testWidgets('landing_offers_no_open_for_an_origin_it_cannot_link', (
      tester,
    ) async {
      await pumpLanding(tester, origin: Uri.parse('ftp://home.example.org'));

      expect(find.text('Files'), findsOneWidget);
      expect(
        find.byWidgetPredicate((w) => w is StubeIcon && w.name == 'copy'),
        findsNothing,
      );
      expect(
        find.byWidgetPredicate((w) => w is StubeIcon && w.name == 'share'),
        findsNothing,
      );
      expect(find.text('Open in browser'), findsNothing);
    });

    for (final dark in [false, true]) {
      for (final (label, size, scale) in [
        ('compact', const Size(320, 640), 1.0),
        ('compact_2x_text', const Size(320, 640), 2.0),
        ('wide', const Size(1100, 700), 1.0),
        ('wide_2x_text', const Size(1100, 700), 2.0),
      ]) {
        testWidgets(
          'landing_is_usable_wide_dark_and_at_large_text_${dark ? 'dark' : 'light'}_$label',
          (tester) async {
            final semantics = tester.ensureSemantics();
            await pumpLanding(
              tester,
              dark: dark,
              textScale: scale,
              size: size,
              serverName: 'The Family Server With A Long Name',
              launch: (url) async => false,
            );

            final button = _openButton('Files');
            await tester.ensureVisible(button);
            await tester.pump();
            final box = tester.getRect(
              find.widgetWithText(FilledButton, 'Open in browser'),
            );
            expect(box.height, greaterThanOrEqualTo(48));
            expect(box.width, greaterThanOrEqualTo(48));
            if (size.width > 800) {
              expect(box.width, lessThanOrEqualTo(480), reason: 'readable');
            }
            await tester.tap(button);
            await tester.pump();
            await tester.ensureVisible(find.text('Try again'));
            expect(find.text('Try again'), findsOneWidget);
            expect(tester.takeException(), isNull);
            semantics.dispose();
          },
        );
      }
    }
  });

  group('moduleAppUrl', () {
    test('keeps_only_the_origin_and_adds_the_app_path', () {
      expect(
        moduleAppUrl(Uri.parse('HTTP://Home.Example.org:80/a?b#c'), 'files'),
        Uri.parse('http://home.example.org/app/files'),
      );
    });

    test('refuses_an_id_that_could_change_the_path', () {
      expect(moduleAppUrl(_origin, 'a/b'), isNull);
      expect(moduleAppUrl(_origin, '%2e%2e'), isNull);
      expect(moduleAppUrl(_origin, 'a' * 33), isNull);
    });
  });

  group('the_default_launcher', () {
    const channel = MethodChannel('plugins.flutter.io/url_launcher');

    tearDown(
      () => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, null),
    );

    test('opens_the_url_in_the_external_browser', () async {
      TestWidgetsFlutterBinding.ensureInitialized();
      final calls = <MethodCall>[];
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (call) async {
            calls.add(call);
            return true;
          });

      final ok = await openInPlatformBrowser(
        Uri.parse('https://home.example.org/app/files'),
      );

      expect(ok, isTrue);
      expect(calls.single.method, 'launch');
      final args = calls.single.arguments as Map<Object?, Object?>;
      expect(args['url'], 'https://home.example.org/app/files');
      expect(args['useSafariVC'], false);
      expect(args['useWebView'], false);
    });

    test('a_refusal_is_a_false_not_an_exception', () async {
      TestWidgetsFlutterBinding.ensureInitialized();
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (call) async => false);

      expect(
        await openInPlatformBrowser(
          Uri.parse('https://home.example.org/app/x'),
        ),
        isFalse,
      );
    });
  });
}
