import 'dart:convert';
import 'dart:io';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'support/host_webview_platform.dart';
import 'support/manifest_fixtures.dart';

void main() {
  final origin = Uri.parse('https://home.example.test');
  const doneUrl = 'https://home.example.test/bff/handoff/done';

  late HostWebViewPlatform platform;
  late HostController page;
  late WebViewController controller;
  late ModuleWebViewHandoff handoff;
  late ModuleWebViewHost host;
  late Map<String, Object?> manifest;
  late List<(ModuleWebViewState, String?, bool)> statuses;

  setUp(() {
    platform = HostWebViewPlatform();
    WebViewPlatform.instance = platform;
    controller = WebViewController();
    page = platform.controllers.single as HostController;
    page.onLoad = (_) async {
      await page.delegate.navigate(doneUrl);
      page.delegate.onPageFinished!(doneUrl);
    };
    manifest = {
      ...manifestJson([manifestModule('files', bundleContract: '^1.1')]),
      'import_map': {
        'imports': {'svelte': '/assets/rt/svelte-abc.js'},
      },
    };
    statuses = [];
    handoff = ModuleWebViewHandoff(
      origin: origin,
      codes: _Codes(),
      controller: controller,
      cookies: _Cookies(),
    );
    host = ModuleWebViewHost(
      moduleId: 'files',
      expectedAccountId: fixtureAccountId,
      expectedHouseholdId: fixtureHouseholdId,
      origin: origin,
      controller: controller,
      handoff: handoff,
      readManifest: () async => manifest,
      assets: HostPageAssets(
        template: File('assets/host/host.html').readAsStringSync(),
        bridge: File('assets/host/host.js').readAsStringSync(),
      ),
      onNavigate: (_, {required replace}) {},
      openExternal: (_) async {},
      mountTimeout: const Duration(milliseconds: 50),
    );
  });

  tearDown(() {
    host.dispose();
    handoff.dispose();
  });

  Widget view() => Directionality(
    textDirection: TextDirection.ltr,
    child: ModuleWebViewHostView(
      host: host,
      controller: controller,
      statusBuilder: (context, state, code, retry) {
        statuses.add((state, code, retry != null));
        return GestureDetector(
          key: const ValueKey('status'),
          behavior: HitTestBehavior.opaque,
          onTap: retry,
          child: const SizedBox.expand(),
        );
      },
    ),
  );

  void post(Map<String, Object?> message) =>
      page.post(bridgeChannelName, jsonEncode(message));

  testWidgets('the_webview_is_covered_until_the_module_mounted', (
    tester,
  ) async {
    await tester.runAsync(() async {
      await host.open();
      await Future<void>.delayed(Duration.zero);
    });
    await tester.pumpWidget(view());

    expect(find.byKey(const ValueKey('fake-webview')), findsOneWidget);
    expect(find.byKey(const ValueKey('status')), findsOneWidget);
    expect(statuses.last, (ModuleWebViewState.loading, null, false));

    post({
      'id': 1,
      'method': 'session.verify',
      'args': {
        'accountId': fixtureAccountId,
        'householdId': fixtureHouseholdId,
      },
    });
    post({
      'id': 2,
      'method': 'ready',
      'args': {'route': '/'},
    });
    await tester.runAsync(() => Future<void>.delayed(Duration.zero));
    await tester.pump();

    expect(find.byKey(const ValueKey('fake-webview')), findsOneWidget);
    expect(find.byKey(const ValueKey('status')), findsNothing);
  });

  testWidgets('a_resize_keeps_the_mounted_webview_without_loading_again', (
    tester,
  ) async {
    addTearDown(tester.view.reset);
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1024, 768);
    await tester.runAsync(() async {
      await host.open();
      await Future<void>.delayed(Duration.zero);
    });
    await tester.pumpWidget(view());
    post({
      'id': 1,
      'method': 'session.verify',
      'args': {
        'accountId': fixtureAccountId,
        'householdId': fixtureHouseholdId,
      },
    });
    post({
      'id': 2,
      'method': 'ready',
      'args': {'route': '/'},
    });
    await tester.runAsync(() => Future<void>.delayed(Duration.zero));
    await tester.pump();
    final webview = tester.element(find.byKey(const ValueKey('fake-webview')));
    final pages = page.pages.length;
    final scripts = page.scripts.length;

    for (final size in const [Size(390, 844), Size(1024, 768)]) {
      tester.view.physicalSize = size;
      await tester.pump();

      expect(tester.getSize(find.byKey(const ValueKey('fake-webview'))), size);
      expect(
        tester.element(find.byKey(const ValueKey('fake-webview'))),
        same(webview),
      );
    }

    expect(host.state, ModuleWebViewState.mounted);
    expect(platform.controllers, hasLength(1));
    expect(page.pages, hasLength(pages));
    expect(page.scripts, hasLength(scripts));
    expect(find.byKey(const ValueKey('status')), findsNothing);
  });

  testWidgets('a_failure_offers_a_retry_that_loads_again', (tester) async {
    await tester.runAsync(() async {
      await host.open();
      await Future<void>.delayed(const Duration(milliseconds: 120));
    });
    await tester.pumpWidget(view());

    expect(host.state, ModuleWebViewState.failed);
    expect(statuses.last, (ModuleWebViewState.failed, 'timeout', true));

    await tester.tap(find.byKey(const ValueKey('status')));
    await tester.runAsync(() => Future<void>.delayed(Duration.zero));
    await tester.pump();

    expect(host.state, ModuleWebViewState.loading);
    expect(page.pages.where((p) => p.baseUrl != null), hasLength(2));
    // The second page's timeout runs out inside the test's clock.
    await tester.pump(const Duration(milliseconds: 100));
    expect(host.failureCode, 'timeout');
  });

  testWidgets('a_module_that_needs_a_newer_app_has_no_retry', (tester) async {
    manifest = {
      ...manifestJson([manifestModule('files', bundleContract: '^2')]),
    };
    await tester.runAsync(() async {
      await host.open();
      await Future<void>.delayed(Duration.zero);
    });
    await tester.pumpWidget(view());

    expect(statuses.last, (ModuleWebViewState.needsNewerApp, null, false));
  });
}

class _Codes implements HandoffCodeSource {
  var _n = 0;

  @override
  Future<HandoffCode> issue() async => HandoffCode('code-${++_n}');
}

class _Cookies implements WebviewCookieStore {
  @override
  Future<void> clear() async {}
}
