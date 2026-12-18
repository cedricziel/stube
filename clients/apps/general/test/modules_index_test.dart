import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules_index.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

final _origin = Uri.parse('https://home.example.org');

ModuleItem _module(
  String id, {
  String version = '1.0.0',
  bool enabled = true,
  String? name,
  String icon = 'folder',
  bool nav = true,
}) => ModuleItem(
  enabled: enabled,
  id: id,
  protocols: const <String>[],
  surface: enabled && nav && name != null
      ? <String, Object?>{
          'nav': <String, Object?>{'name': name, 'icon': icon},
        }
      : null,
  version: version,
);

ModuleHostMode _browserOnly(ModuleItem module) => ModuleHostMode.browser;

Future<void> _pump(
  WidgetTester tester, {
  required List<ModuleItem> modules,
  ModuleHostMode Function(ModuleItem)? hostModeOf,
  Uri? origin,
  ModuleBrowserLauncher? launch,
  bool dark = false,
  double textScale = 1,
}) => tester.pumpWidget(
  MaterialApp(
    theme: dark ? StubeTheme.dark() : StubeTheme.light(),
    builder: (context, child) => MediaQuery(
      data: MediaQuery.of(context)
          .copyWith(textScaler: TextScaler.linear(textScale)),
      child: child!,
    ),
    home: Scaffold(
      body: ModulesIndex(
        modules: modules,
        serverOrigin: origin ?? _origin,
        hostModeOf: hostModeOf ?? _browserOnly,
        openInBrowser: launch ?? (url) async => true,
      ),
    ),
  ),
);

Finder _openButton(String module) =>
    find.bySemanticsLabel('Open $module in browser');

void main() {
  testWidgets('index_lists_web_and_native_modules', (tester) async {
    await _pump(
      tester,
      modules: [
        _module('photos', version: '0.4.2', name: 'Photos', icon: 'image'),
        _module('files', version: '1.2.0', name: 'Files'),
      ],
      hostModeOf: (module) =>
          module.id == 'photos' ? ModuleHostMode.native : ModuleHostMode.web,
    );

    expect(find.text('Files'), findsOneWidget);
    expect(find.text('Web · Version 1.2.0'), findsOneWidget);
    expect(find.text('https://home.example.org/app/files'), findsOneWidget);
    expect(find.text('Photos'), findsOneWidget);
    expect(find.text('Native · Version 0.4.2'), findsOneWidget);
    expect(find.text('https://home.example.org/app/photos'), findsOneWidget);
    // By name, as the web shell orders them.
    expect(
      tester.getTopLeft(find.text('Files')).dy,
      lessThan(tester.getTopLeft(find.text('Photos')).dy),
    );
    expect(
      find.byWidgetPredicate((w) => w is StubeIcon && w.name == 'image'),
      findsOneWidget,
    );
  });

  testWidgets('a_module_the_app_cannot_host_is_listed_as_browser', (
    tester,
  ) async {
    await _pump(
      tester,
      modules: [_module('files', name: 'Files')],
      hostModeOf: _browserOnly,
    );

    expect(find.text('Browser · Version 1.0.0'), findsOneWidget);
    expect(find.textContaining('Native'), findsNothing);
    expect(find.textContaining('Web'), findsNothing);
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

      await tester.tap(_openButton('Files'));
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

    await tester.tap(_openButton('Files'));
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

    await tester.tap(_openButton('Files'));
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

    await tester.tap(_openButton('Files'));
    await tester.pump();
    await tester.tap(_openButton('Files'), warnIfMissed: false);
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
    expect(_openButton('Music'), findsNothing);
    expect(opened, isEmpty);
  });

  group('an_origin_or_module_id_that_cannot_be_linked_offers_no_open', () {
    for (final id in ['Files', 'files/../admin', '..', 'files?x=1', '', '-x']) {
      testWidgets('module_id_${id.isEmpty ? 'empty' : id}', (tester) async {
        await _pump(tester, modules: [_module(id, name: 'Files')]);

        expect(find.text('Files'), findsOneWidget);
        expect(find.textContaining('/app/'), findsNothing);
        expect(find.text('Open in browser'), findsNothing);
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
        expect(find.text('Open in browser'), findsNothing);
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
          _module('photos', name: 'Photos', icon: 'image'),
        ],
        launch: (url) async => false,
      );
      await tester.tap(_openButton('Files'));
      await tester.pump();

      expect(tester.takeException(), isNull);
    });
  }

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
