import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'support/host_webview_platform.dart';
import 'support/manifest_fixtures.dart';

void main() {
  final origin = Uri.parse('https://home.example.test');
  const doneUrl = 'https://home.example.test/bff/handoff/done';
  const baseUrl = 'https://home.example.test/';

  late HostWebViewPlatform platform;
  late HostController page;
  late WebViewController controller;
  late _Cookies cookies;
  late ModuleWebViewHandoff handoff;
  late HostPageAssets assets;
  late Map<String, Object?> manifest;
  late List<String> events;
  late List<String> navigations;

  Map<String, Object?> manifestFor({String bundleContract = '^1.1'}) => {
    ...manifestJson([manifestModule('files', bundleContract: bundleContract)]),
    'import_map': {
      'imports': {'svelte': '/assets/rt/svelte-abc.js'},
    },
  };

  ModuleWebViewHost make({
    Duration mountTimeout = const Duration(seconds: 30),
    Duration closeAnswerTimeout = const Duration(seconds: 5),
    void Function(String)? onTitle,
    void Function(String, ToastKind)? onToast,
  }) => ModuleWebViewHost(
    moduleId: 'files',
    origin: origin,
    controller: controller,
    handoff: handoff,
    readManifest: () async {
      events.add('manifest');
      return manifest;
    },
    assets: assets,
    onNavigate: (path, {required replace}) =>
        navigations.add('$path replace=$replace'),
    onTitle: onTitle,
    onToast: onToast,
    mountTimeout: mountTimeout,
    closeAnswerTimeout: closeAnswerTimeout,
  );

  String reply(String raw) {
    final id = (jsonDecode(raw) as Map)['id'];
    return page.scripts.lastWhere(
      (s) => s.startsWith('window.__stubeBridgeReply($id,'),
    );
  }

  void post(Map<String, Object?> message) =>
      page.post(bridgeChannelName, jsonEncode(message));

  Future<void> settle() => Future<void>.delayed(Duration.zero);

  setUp(() {
    platform = HostWebViewPlatform();
    WebViewPlatform.instance = platform;
    controller = WebViewController();
    page = platform.controllers.single as HostController;
    // The handoff's server: the first code lands on the done page.
    page.onLoad = (request) async {
      events.add('handoff');
      await page.delegate.navigate(doneUrl);
      page.delegate.onPageFinished!(doneUrl);
    };
    cookies = _Cookies();
    events = [];
    navigations = [];
    manifest = manifestFor();
    assets = HostPageAssets(
      template: File('assets/host/host.html').readAsStringSync(),
      bridge: File('assets/host/host.js').readAsStringSync(),
    );
    handoff = ModuleWebViewHandoff(
      origin: origin,
      codes: _Codes(),
      controller: controller,
      cookies: cookies,
    );
  });

  tearDown(() => handoff.dispose());

  test('ready_handoff_loads_the_host_page_with_the_origin_as_base', () async {
    final host = make();
    await host.open();
    await settle();

    // The manifest is read, and the page loads, only once the web session is.
    expect(events, ['handoff', 'manifest']);
    expect(page.pages.single.baseUrl, baseUrl);
    expect(page.javaScriptMode, JavaScriptMode.unrestricted);
    expect(page.channels.keys, [bridgeChannelName]);
    final html = page.pages.single.html;
    expect(html, contains('Content-Security-Policy'));
    expect(html, contains('/assets/rt/svelte-abc.js'));
    expect(html, contains('/ui/modules/files/index.js'));
    expect(host.state, ModuleWebViewState.loading);
  });

  test('no_token_or_code_reaches_the_page', () async {
    final host = make();
    await host.open();
    await settle();

    final html = page.pages.single.html;
    expect(html, isNot(contains('code-1')));
    expect(
      html,
      isNot(
        matches(RegExp('bearer|refresh|access_token', caseSensitive: false)),
      ),
    );
    expect(page.scripts, isEmpty);
    expect(host.failureCode, isNull);
  });

  test('page_reporting_ready_mounts_the_module', () async {
    final host = make();
    await host.open();
    await settle();

    post({
      'id': 1,
      'method': 'ready',
      'args': {'route': '/'},
    });
    await settle();

    expect(host.state, ModuleWebViewState.mounted);
    expect(reply('{"id":1}'), 'window.__stubeBridgeReply(1, {"result":null})');
  });

  test('page_that_fails_to_mount_fails_the_host', () async {
    final host = make();
    await host.open();
    await settle();

    post({
      'id': 1,
      'method': 'failed',
      'args': {'code': 'mount-failed', 'message': 'files could not be loaded'},
    });
    await settle();

    expect(host.state, ModuleWebViewState.failed);
    expect(host.failureCode, 'mount-failed');
  });

  test('page_that_never_reports_fails_after_the_timeout', () async {
    final host = make(mountTimeout: const Duration(milliseconds: 20));
    await host.open();
    await Future<void>.delayed(const Duration(milliseconds: 60));

    expect(host.state, ModuleWebViewState.failed);
    expect(host.failureCode, 'timeout');
  });

  test('bundle_needing_a_newer_contract_is_not_mounted', () async {
    manifest = manifestFor(bundleContract: '^2');
    final host = make();
    await host.open();
    await settle();

    expect(host.state, ModuleWebViewState.needsNewerApp);
    expect(page.pages, isEmpty);
    expect(page.channels, isEmpty);
  });

  test('module_the_session_may_not_read_is_not_mounted', () async {
    manifest = {
      ...manifestJson([manifestModule('files', authorized: false)]),
    };
    final host = make();
    await host.open();
    await settle();

    expect(host.state, ModuleWebViewState.forbidden);
    expect(page.pages, isEmpty);
  });

  test('module_without_a_bundle_is_not_mounted', () async {
    manifest = manifestJson([manifestModule('files', bundleContract: null)]);
    final host = make();
    await host.open();
    await settle();

    expect(host.state, ModuleWebViewState.noBundle);
    expect(page.pages, isEmpty);
  });

  test('navigation_is_refused_except_the_pages_own_load', () async {
    final host = make();
    await host.open();
    await settle();
    final delegate = page.delegate;

    // The page's own load while it loads, and a blank page, are allowed.
    expect(await delegate.navigate(baseUrl), NavigationDecision.navigate);
    expect(await delegate.navigate('about:blank'), NavigationDecision.navigate);
    // Another origin, the server's own sign-in or API pages and a repeat of the
    // page are refused: the app routes them in 24.3.
    delegate.onPageFinished!(baseUrl);
    for (final url in [
      'https://elsewhere.example/',
      '${baseUrl}oauth/authorize',
      '${baseUrl}api/v1/files/1/content',
      baseUrl,
      'http://home.example.test/',
    ]) {
      expect(
        await delegate.navigate(url),
        NavigationDecision.prevent,
        reason: url,
      );
    }
    expect(host.state, ModuleWebViewState.loading);
  });

  test('navigate_records_the_module_relative_route', () async {
    final host = make();
    await host.open();
    await settle();

    post({
      'id': 4,
      'method': 'navigate',
      'args': {'path': '/folder/stube:files:folder:1', 'replace': false},
    });
    post({
      'id': 5,
      'method': 'navigate',
      'args': {'path': '/a/../b', 'replace': true},
    });
    post({
      'id': 6,
      'method': 'navigate',
      'args': {'path': '/other', 'replace': true},
    });
    await settle();

    expect(navigations, [
      '/folder/stube:files:folder:1 replace=false',
      '/other replace=true',
    ]);
    expect(reply('{"id":5}'), contains('"invalid-argument"'));
  });

  test('services_the_app_lacks_answer_unavailable_and_are_counted', () async {
    final host = make();
    await host.open();
    await settle();

    for (final (id, method) in [
      (1, 'progress'),
      (2, 'progress'),
      (3, 'events.subscribe'),
      (4, 'objects.open'),
      (5, 'dnd.offer'),
      (6, 'window.setTitle'),
      (7, 'toast'),
    ]) {
      post({
        'id': id,
        'method': method,
        'args': {'title': 'Files'},
      });
    }
    await settle();

    expect(reply('{"id":1}'), contains('"unavailable"'));
    expect(reply('{"id":4}'), contains('"unavailable"'));
    expect(host.unavailableServices, {
      'progress': 2,
      'events.subscribe': 1,
      'objects.open': 1,
      'dnd.offer': 1,
      'window.setTitle': 1,
      'toast': 1,
    });
    expect(reply('{"id":7}'), contains('"unavailable"'));
  });

  test('bridge_toast_reaches_the_app_with_its_kind', () async {
    final toasts = <String>[];
    final host = make(
      onToast: (message, kind) => toasts.add('${kind.name}: $message'),
    );
    await host.open();
    await settle();

    // The bytes the real Files bundle posts (web/e2e/files.test.ts).
    post({
      'id': 1,
      'method': 'toast',
      'args': {'message': 'report.pdf could not be opened.', 'kind': 'error'},
    });
    post({
      'id': 2,
      'method': 'toast',
      'args': {'message': 'Link copied.', 'kind': 'info'},
    });
    post({
      'id': 3,
      'method': 'toast',
      'args': {'message': 'Scanning.', 'kind': 'success'},
    });
    await settle();

    expect(toasts, [
      'error: report.pdf could not be opened.',
      'info: Link copied.',
      'success: Scanning.',
    ]);
    expect(reply('{"id":1}'), contains('"result":null'));
    expect(host.unavailableServices, isEmpty);
  });

  test('malformed_toast_is_refused_and_shown_nowhere', () async {
    final toasts = <String>[];
    final host = make(onToast: (message, kind) => toasts.add(message));
    await host.open();
    await settle();

    for (final (id, args) in <(int, Map<String, Object?>)>[
      (1, {'message': '', 'kind': 'info'}),
      (2, {'message': 'x' * 501, 'kind': 'info'}),
      (3, {'message': 'Boom', 'kind': 'fatal'}),
      (4, {'message': 'Boom'}),
      (5, {'message': 7, 'kind': 'info'}),
    ]) {
      post({'id': id, 'method': 'toast', 'args': args});
    }
    await settle();

    expect(toasts, isEmpty);
    for (var id = 1; id <= 5; id++) {
      expect(
        reply('{"id":$id}'),
        contains('"invalid-argument"'),
        reason: '$id',
      );
    }
    expect(host.unavailableServices, isEmpty);
  });

  test('window_members_with_a_callback_reach_it', () async {
    final titles = <String>[];
    final host = make(onTitle: titles.add);
    await host.open();
    await settle();

    post({
      'id': 1,
      'method': 'window.setTitle',
      'args': {'title': 'Reports'},
    });
    post({
      'id': 2,
      'method': 'window.setTitle',
      'args': {'title': 7},
    });
    await settle();

    expect(titles, ['Reports']);
    expect(reply('{"id":2}'), contains('"invalid-argument"'));
    expect(host.unavailableServices, isEmpty);
  });

  test('unknown_malformed_and_oversized_messages_reach_nothing', () async {
    final host = make();
    await host.open();
    await settle();

    post({'id': 1, 'method': 'camera.capture', 'args': <String, Object?>{}});
    page.post(bridgeChannelName, 'not json');
    page.post(bridgeChannelName, jsonEncode(['id', 1]));
    post({'id': 'one', 'method': 'navigate', 'args': <String, Object?>{}});
    page.post(bridgeChannelName, 'x' * 300000);
    await settle();

    expect(page.scripts, hasLength(1));
    expect(reply('{"id":1}'), contains('"unknown-method"'));
    expect(host.unavailableServices, isEmpty);
    expect(navigations, isEmpty);
  });

  test('unauthenticated_page_ends_the_web_session', () async {
    final host = make();
    await host.open();
    await settle();

    post({'id': 1, 'method': 'unauthenticated', 'args': <String, Object?>{}});
    await settle();

    expect(handoff.state, ModuleWebViewHandoffState.signInRequired);
    expect(host.state, ModuleWebViewState.signInRequired);
    expect(cookies.clears, 1);
    // The webview is blank and the bridge no longer answers.
    expect(page.pages.last.html, ModuleWebViewHandoff.blankPage);
    final answered = page.scripts.length;
    post({
      'id': 2,
      'method': 'navigate',
      'args': {'path': '/x'},
    });
    await settle();
    expect(page.scripts, hasLength(answered));
  });

  test('ended_handoff_ends_the_host', () async {
    final host = make();
    await host.open();
    await settle();

    await handoff.end();

    expect(host.state, ModuleWebViewState.ended);
    expect(cookies.clears, 1);
  });

  test('theme_and_route_changes_are_pushed_to_the_page', () async {
    final host = make();
    await host.open();
    await settle();

    await host.updateTheme(const HostTheme(scheme: 'dark', contrast: 'more'));
    await host.routeChanged('/folder/x');
    await expectLater(host.routeChanged('/a/../b'), throwsArgumentError);

    expect(
      page.scripts,
      containsAllInOrder([
        'window.__stubeBridgePush("theme", {"scheme":"dark","contrast":"more","reducedMotion":false})',
        'window.__stubeBridgePush("route", {"path":"/folder/x"})',
      ]),
    );
  });

  test('close_waits_for_the_modules_guards', () async {
    final host = make();
    await host.open();
    await settle();

    final closing = host.requestClose();
    await settle();
    final push = page.scripts.last;
    expect(push, startsWith('window.__stubeBridgePush("beforeClose"'));
    final token = RegExp(r'"token":"(\w+)"').firstMatch(push)![1];
    post({
      'id': 9,
      'method': 'beforeClose.answer',
      'args': {'token': token, 'allow': false},
    });

    expect(await closing, isFalse);
  });

  test('close_is_not_held_by_a_silent_guard', () async {
    final host = make(closeAnswerTimeout: const Duration(milliseconds: 20));
    await host.open();
    await settle();

    expect(await host.requestClose(), isTrue);
  });

  test('unreadable_manifest_fails_without_loading_a_page', () async {
    final host = ModuleWebViewHost(
      moduleId: 'files',
      origin: origin,
      controller: controller,
      handoff: handoff,
      readManifest: () =>
          throw const UiManifestException(UiManifestFailure.unavailable),
      assets: assets,
      onNavigate: (_, {required replace}) {},
    );
    await host.open();
    await settle();

    expect(host.state, ModuleWebViewState.failed);
    expect(host.failureCode, 'manifest');
    expect(page.pages, isEmpty);
  });

  test('manifest_the_server_refuses_ends_the_web_session', () async {
    final host = ModuleWebViewHost(
      moduleId: 'files',
      origin: origin,
      controller: controller,
      handoff: handoff,
      readManifest: () =>
          throw const UiManifestException(UiManifestFailure.signInAgain),
      assets: assets,
      onNavigate: (_, {required replace}) {},
    );
    await host.open();
    await settle();

    expect(host.state, ModuleWebViewState.signInRequired);
    expect(cookies.clears, 1);
  });
}

class _Codes implements HandoffCodeSource {
  var _n = 0;

  @override
  Future<HandoffCode> issue() async => HandoffCode('code-${++_n}');
}

class _Cookies implements WebviewCookieStore {
  var clears = 0;

  @override
  Future<void> clear() async => clears++;
}
