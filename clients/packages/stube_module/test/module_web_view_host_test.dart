import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:stube_api/stube_api.dart' show StubeProblem;
import 'package:stube_module/module_web_view.dart';
import 'package:stube_module/stube_module.dart'
    show ObjectNotFound, ObjectNotSavable, ObjectRef;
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
  late List<Uri> opened;

  Map<String, Object?> manifestFor({
    String bundleContract = '^1.1',
    List<Map<String, Object?>> others = const [],
    List<Map<String, String>> openWith = const [
      {'mime': '*/*', 'route': '/files/file/{id}'},
    ],
  }) => {
    ...manifestJson([
      manifestModule(
        'files',
        bundleContract: bundleContract,
        openWith: openWith,
      ),
      ...others,
    ]),
    'import_map': {
      'imports': {'svelte': '/assets/rt/svelte-abc.js'},
    },
  };

  ModuleWebViewHost make({
    Duration mountTimeout = const Duration(seconds: 30),
    Duration closeAnswerTimeout = const Duration(seconds: 5),
    void Function(String)? onTitle,
    void Function(String, ToastKind)? onToast,
    Future<List<ObjectRef>> Function(List<String> ids)? resolve,
    Future<bool> Function(String id)? save,
    Future<bool> Function({required String name, required List<int> bytes})?
    saveText,
    ModuleProgressSink? progress,
  }) => ModuleWebViewHost(
    moduleId: 'files',
    expectedAccountId: fixtureAccountId,
    expectedHouseholdId: fixtureHouseholdId,
    openExternal: (uri) async => opened.add(uri),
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
    resolveObjects: resolve,
    saveObject: save,
    saveText: saveText,
    progress: progress,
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

  /// What the page does once it has read the web session: asks the app to
  /// check it, then (when the app agrees) reports that the module mounted.
  Future<void> verifySession({
    int id = 1,
    String account = fixtureAccountId,
    String household = fixtureHouseholdId,
  }) async {
    post({
      'id': id,
      'method': 'session.verify',
      'args': {'accountId': account, 'householdId': household},
    });
    await settle();
  }

  Future<void> mount(ModuleWebViewHost host) async {
    await host.open();
    await settle();
    await verifySession();
    post({
      'id': 2,
      'method': 'ready',
      'args': {'route': '/'},
    });
    await settle();
  }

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
    opened = [];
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

  test('the_next_page_starts_in_the_new_locale', () async {
    final host = make()..locale = 'de';
    await host.open();
    await settle();
    expect(page.pages.last.html, contains('"locale":"de"'));

    host.locale = 'en-GB';
    expect(page.pages.last.html, contains('"locale":"de"'));
    post({
      'id': 1,
      'method': 'failed',
      'args': {'code': 'whatever', 'message': 'x'},
    });
    await settle();
    await host.retry();
    await settle();
    expect(page.pages.last.html, contains('"locale":"en-GB"'));
  });

  test('page_reporting_ready_mounts_the_module', () async {
    final host = make();
    await mount(host);

    expect(host.state, ModuleWebViewState.mounted);
    expect(reply('{"id":1}'), contains('{"result":{"verified":true}}'));
    expect(reply('{"id":2}'), 'window.__stubeBridgeReply(2, {"result":null})');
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

  test('only_the_key_in_the_page_opens_a_call', () async {
    final host = make();
    await host.open();
    await settle();
    final key = RegExp('"linkKey":"([^"]{22,})"')
        .firstMatch(page.pages.last.html);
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
    await settle();
    for (final (id, proof) in [(3, 'guess'), (4, key![1])]) {
      post({
        'id': id,
        'method': 'links.open',
        'args': {'url': 'tel:+4912345', 'key': proof},
      });
      await settle();
      expect(opened, hasLength(id - 3));
    }

    final other = make();
    await other.open();
    await settle();
    expect(page.pages.last.html, isNot(contains(key[1]!)));
  });

  test('navigation_is_confined_to_the_page_and_the_platform_browser', () async {
    final host = make();
    await host.open();
    await settle();
    final delegate = page.delegate;

    // The page's own load while it loads, and a blank page, are allowed.
    expect(await delegate.navigate(baseUrl), NavigationDecision.navigate);
    expect(await delegate.navigate('about:blank'), NavigationDecision.navigate);
    delegate.onPageFinished!(baseUrl);
    // Same-origin pages would replace the module, so they and a repeat of the
    // page are refused; sign-in and other origins go to the platform browser.
    for (final url in [
      '${baseUrl}api/v1/files/1/content',
      '${baseUrl}app/files',
      baseUrl,
      '${baseUrl}bff/handoff?return_to=/bff/handoff/done',
      'intent://scan',
      'https://user:pw@home.example.test/',
    ]) {
      expect(
        await delegate.navigate(url),
        NavigationDecision.prevent,
        reason: url,
      );
    }
    expect(opened, isEmpty);
    for (final url in [
      'https://elsewhere.example/',
      '${baseUrl}oauth/authorize',
      'http://home.example.test/',
    ]) {
      expect(
        await delegate.navigate(url),
        NavigationDecision.prevent,
        reason: url,
      );
    }
    expect(opened.map((u) => u.toString()), [
      'https://elsewhere.example/',
      '${baseUrl}oauth/authorize',
      'http://home.example.test/',
    ]);
    // A hidden frame never launches an app.
    expect(
      await delegate.navigate('https://ads.example/', main: false),
      NavigationDecision.prevent,
    );
    expect(opened, hasLength(3));
    expect(host.state, ModuleWebViewState.loading);
  });

  test(
    'a_401_from_the_server_ends_the_web_session_and_asks_to_sign_in',
    () async {
      final host = make();
      await mount(host);

      page.delegate.onHttpError!(
        HttpResponseError(
          response: WebResourceResponse(
            uri: Uri.parse('${baseUrl}api/v1/files'),
            statusCode: 401,
          ),
        ),
      );
      await settle();

      expect(host.state, ModuleWebViewState.signInRequired);
      expect(handoff.state, ModuleWebViewHandoffState.signInRequired);
      expect(cookies.clears, 1);
    },
  );

  test('a_failed_page_load_fails_the_host', () async {
    final host = make();
    await host.open();
    await settle();

    page.delegate.onWebResourceError!(
      const WebResourceError(
        errorCode: -1,
        description: 'offline',
        isForMainFrame: true,
      ),
    );
    await settle();

    expect(host.state, ModuleWebViewState.failed);
    expect(host.failureCode, 'load-failed');
    expect(page.pages.last.html, ModuleWebViewHandoff.blankPage);
  });

  test('ready_before_the_session_is_verified_is_refused', () async {
    final host = make();
    await host.open();
    await settle();

    post({
      'id': 1,
      'method': 'ready',
      'args': {'route': '/'},
    });
    await settle();

    expect(host.state, ModuleWebViewState.loading);
    expect(reply('{"id":1}'), contains('"out-of-order"'));
  });

  test('session_of_another_household_is_refused_and_ended', () async {
    final host = make();
    await host.open();
    await settle();

    await verifySession(
      household: 'stube:core:household:0190c1c2-0000-7000-8000-0000000000ff',
    );
    expect(reply('{"id":1}'), contains('"session-mismatch"'));
    post({
      'id': 2,
      'method': 'failed',
      'args': {'code': 'session-mismatch', 'message': 'no'},
    });
    await settle();

    expect(host.state, ModuleWebViewState.failed);
    expect(host.failureCode, 'session-mismatch');
    // The cookie of someone else's session does not stay in the webview.
    expect(cookies.clears, 1);
    expect(page.pages.last.html, ModuleWebViewHandoff.blankPage);
    // A page that skips the answer cannot mount anyway.
    post({
      'id': 3,
      'method': 'ready',
      'args': {'route': '/'},
    });
    await settle();
    expect(host.state, ModuleWebViewState.failed);
  });

  test('session_of_another_account_is_refused', () async {
    final host = make();
    await host.open();
    await settle();

    await verifySession(
      account: 'stube:core:account:0190c1c2-0000-7000-8000-0000000000ff',
    );

    expect(reply('{"id":1}'), contains('"session-mismatch"'));
    expect(host.state, ModuleWebViewState.loading);
  });

  test('the_session_is_verified_once_per_page', () async {
    final host = make();
    await host.open();
    await settle();

    await verifySession();
    await verifySession(id: 2, household: 'stube:core:household:other');

    expect(reply('{"id":2}'), contains('"out-of-order"'));
  });

  test('manifest_for_another_household_renders_nothing', () async {
    manifest = {
      ...manifestFor(),
      ...manifestJson(
        [manifestModule('files')],
        household: 'stube:core:household:0190c1c2-0000-7000-8000-0000000000ff',
      ),
    };
    final host = make();
    await host.open();
    await settle();

    expect(host.state, ModuleWebViewState.failed);
    expect(host.failureCode, 'session-mismatch');
    expect(page.pages, [(html: ModuleWebViewHandoff.blankPage, baseUrl: null)]);
    expect(cookies.clears, 1);
  });

  test(
    'manifest_read_that_finishes_after_the_session_ended_is_dropped',
    () async {
      final answer = Completer<Map<String, Object?>>();
      final host = ModuleWebViewHost(
        moduleId: 'files',
        expectedAccountId: fixtureAccountId,
        expectedHouseholdId: fixtureHouseholdId,
        openExternal: (_) async {},
        origin: origin,
        controller: controller,
        handoff: handoff,
        readManifest: () => answer.future,
        assets: assets,
        onNavigate: (_, {required replace}) {},
      );
      await host.open();
      await settle();

      await handoff.end();
      answer.complete(manifest);
      await settle();

      expect(host.state, ModuleWebViewState.ended);
      expect(page.pages.map((p) => p.html), [ModuleWebViewHandoff.blankPage]);
    },
  );

  test('unknown_failure_codes_are_read_as_a_mount_failure', () async {
    final host = make();
    await host.open();
    await settle();

    post({
      'id': 1,
      'method': 'failed',
      'args': {'code': 'whatever', 'message': 'x'},
    });
    await settle();

    expect(host.failureCode, 'mount-failed');
  });

  test('retry_after_a_failure_signs_in_again_and_loads_a_new_page', () async {
    final host = make(mountTimeout: const Duration(milliseconds: 20));
    await host.open();
    await Future<void>.delayed(const Duration(milliseconds: 60));
    expect(host.state, ModuleWebViewState.failed);

    await host.retry();
    await settle();

    expect(host.state, ModuleWebViewState.loading);
    expect(host.failureCode, isNull);
    expect(events, ['handoff', 'manifest', 'handoff', 'manifest']);
    final loaded = page.pages.where((p) => p.baseUrl == baseUrl);
    expect(loaded, hasLength(2));
    // The page of the first attempt was replaced, not left running.
    expect(
      page.pages.map((p) => p.html),
      contains(ModuleWebViewHandoff.blankPage),
    );
    expect(page.channels.keys, [bridgeChannelName]);

    await verifySession();
    post({
      'id': 2,
      'method': 'ready',
      'args': {'route': '/'},
    });
    await settle();
    expect(host.state, ModuleWebViewState.mounted);
  });

  test('retry_does_nothing_unless_the_host_failed_or_needs_sign_in', () async {
    final host = make();
    await mount(host);

    await host.retry();
    expect(host.state, ModuleWebViewState.mounted);
    expect(events, ['handoff', 'manifest']);

    await handoff.end();
    await host.retry();
    expect(host.state, ModuleWebViewState.ended);
    expect(events, ['handoff', 'manifest']);
  });

  test('retry_after_a_mismatch_replaces_the_foreign_session', () async {
    final host = make();
    await host.open();
    await settle();
    post({
      'id': 1,
      'method': 'failed',
      'args': {'code': 'session-mismatch', 'message': 'no'},
    });
    await settle();
    expect(host.state, ModuleWebViewState.failed);

    await host.retry();
    await settle();

    expect(host.state, ModuleWebViewState.loading);
    expect(events.where((e) => e == 'handoff'), hasLength(2));
    await verifySession();
    expect(reply('{"id":1}'), contains('{"result":{"verified":true}}'));
  });

  test('messages_of_a_page_from_before_a_retry_are_not_answered', () async {
    final host = make(mountTimeout: const Duration(milliseconds: 20));
    await host.open();
    await Future<void>.delayed(const Duration(milliseconds: 60));
    final before = page.scripts.length;
    await host.retry();
    await settle();

    // The channel is shared, so a late message reaches the new page's bridge,
    // which has not been asked to verify yet and so cannot be made ready.
    post({
      'id': 9,
      'method': 'ready',
      'args': {'route': '/'},
    });
    await settle();

    expect(host.state, ModuleWebViewState.loading);
    expect(page.scripts.length, greaterThan(before));
  });

  test('disposed_host_answers_and_navigates_nothing', () async {
    final host = make();
    await mount(host);
    host.dispose();
    final answered = page.scripts.length;

    post({
      'id': 3,
      'method': 'navigate',
      'args': {'path': '/x'},
    });
    await settle();

    expect(page.scripts, hasLength(answered));
    expect(navigations, isEmpty);
    expect(
      await page.delegate.navigate('${baseUrl}x'),
      NavigationDecision.prevent,
    );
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
      (8, 'objects.save'),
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
      'objects.save': 1,
    });
    expect(reply('{"id":7}'), contains('"unavailable"'));
    expect(reply('{"id":8}'), contains('"unavailable"'));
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

  group('objects.open', () {
    const fileId = 'stube:files:file:0190aa00-0000-7000-8000-000000000003';
    const photoId = 'stube:photos:asset:0190bb00-0000-7000-8000-000000000004';

    ObjectRef file({String? mime = 'text/plain', String? deepLink}) =>
        ObjectRef(
          id: fileId,
          type: 'files/file',
          mime: mime,
          deepLink: deepLink ?? '/files/file/$fileId',
        );

    void open(int id, Object? object, {Object? mime}) => post({
      'id': id,
      'method': 'objects.open',
      'args': {'object': object, 'mime': mime, 'newWindow': false},
    });

    const pushPrefix = 'window.__stubeBridgePush("route", ';

    /// The route pushes the page was sent, in order.
    List<String> routes() => [
      for (final script in page.scripts)
        if (script.startsWith(pushPrefix))
          (jsonDecode(script.substring(pushPrefix.length, script.length - 1))
                  as Map)['path']!
              as String,
    ];

    test('opens_a_file_in_the_viewer_and_back_returns_to_the_folder', () async {
      final asked = <List<String>>[];
      final host = make(
        resolve: (ids) async {
          asked.add(ids);
          return [file()];
        },
      );
      await mount(host);

      open(3, fileId, mime: 'application/pdf');
      await settle();

      // The page's media type is a hint the app ignores: the server says what
      // the object is.
      expect(asked, [
        [fileId],
      ]);
      expect(
        reply('{"id":3}'),
        'window.__stubeBridgeReply(3, {"result":null})',
      );
      // The app records the step as it does for the module's own navigation,
      // and the page shows the viewer.
      expect(navigations, ['/file/$fileId replace=false']);
      expect(routes(), ['/file/$fileId']);
      expect(host.unavailableServices, isEmpty);

      // Back is the app's gesture: the module hears it as any route change.
      await host.routeChanged('/folder/stube:files:folder:2');
      expect(routes(), ['/file/$fileId', '/folder/stube:files:folder:2']);
    });

    test('a_ref_the_page_supplies_is_never_trusted', () async {
      manifest = manifestFor(
        others: [
          manifestModule(
            'photos',
            openWith: [
              {'mime': 'image/*', 'route': '/photos/asset/{id}'},
            ],
          ),
        ],
      );
      final asked = <List<String>>[];
      final host = make(
        resolve: (ids) async {
          asked.add(ids);
          return [file(mime: 'image/png')];
        },
      );
      await mount(host);

      // The page claims a deep link into another module and a photo's type.
      open(3, {
        'id': fileId,
        'type': 'photos/asset',
        'mime': 'image/png',
        'deepLink': '/photos/asset/$photoId',
      }, mime: 'image/png');
      await settle();

      expect(asked, [
        [fileId],
      ]);
      // Photos handles `image/*`, but only this module's viewer is chosen.
      expect(navigations, ['/file/$fileId replace=false']);
      expect(routes(), ['/file/$fileId']);
      expect(reply('{"id":3}'), contains('"result":null'));
    });

    test('an_object_the_household_cannot_see_opens_nothing', () async {
      final host = make(resolve: (ids) async => []);
      await mount(host);

      open(3, fileId);
      await settle();

      expect(reply('{"id":3}'), contains('"not-found"'));
      expect(navigations, isEmpty);
      expect(routes(), isEmpty);
    });

    test('a_lookup_the_server_rejects_as_invalid_is_not_found', () async {
      final host = make(
        resolve: (ids) async => throw StubeProblem(
          type: 'urn:stube:problem:validation',
          title: 'Invalid',
          detail: 'bearer secret-token for $fileId',
          status: 400,
        ),
      );
      await mount(host);

      open(3, fileId);
      await settle();

      expect(reply('{"id":3}'), contains('"not-found"'));
      expect(page.scripts.join(), isNot(contains('secret-token')));
      expect(navigations, isEmpty);
    });

    test('a_failing_lookup_answers_failed_without_its_detail', () async {
      final host = make(
        resolve: (ids) async => throw StubeProblem(
          type: 'urn:stube:problem:internal',
          title: 'Boom',
          detail: 'bearer secret-token',
          status: 500,
        ),
      );
      await mount(host);

      open(3, fileId);
      await settle();

      expect(reply('{"id":3}'), contains('"failed"'));
      expect(page.scripts.join(), isNot(contains('secret-token')));
      expect(navigations, isEmpty);
      expect(routes(), isEmpty);
    });

    test('an_object_of_another_module_is_not_opened_here', () async {
      manifest = manifestFor(others: [manifestModule('photos')]);
      final host = make(
        resolve: (ids) async => [
          const ObjectRef(
            id: photoId,
            type: 'photos/asset',
            deepLink: '/photos/asset/$photoId',
          ),
        ],
      );
      await mount(host);

      open(3, photoId);
      await settle();

      expect(reply('{"id":3}'), contains('"unsupported"'));
      expect(navigations, isEmpty);
      expect(routes(), isEmpty);
      expect(host.state, ModuleWebViewState.mounted);
    });

    test('a_deep_link_that_climbs_out_of_the_module_is_refused', () async {
      final host = make(
        resolve: (ids) async => [
          const ObjectRef(
            id: fileId,
            type: 'files/folder',
            deepLink: '/files/../photos/asset/x',
          ),
        ],
      );
      await mount(host);

      open(3, fileId);
      await settle();

      expect(reply('{"id":3}'), contains('"failed"'));
      expect(navigations, isEmpty);
      expect(routes(), isEmpty);
    });

    test('a_handler_route_in_another_module_is_refused', () async {
      manifest = manifestFor(
        openWith: [
          {'mime': '*/*', 'route': '/photos/asset/{id}'},
        ],
      );
      final host = make(resolve: (ids) async => [file()]);
      await mount(host);

      open(3, fileId);
      await settle();

      expect(reply('{"id":3}'), contains('"failed"'));
      expect(navigations, isEmpty);
      expect(routes(), isEmpty);
    });

    test('malformed_requests_never_reach_the_lookup', () async {
      final asked = <List<String>>[];
      final host = make(
        resolve: (ids) async {
          asked.add(ids);
          return [file()];
        },
      );
      await mount(host);

      var id = 3;
      for (final object in <Object?>[
        null,
        7,
        '',
        'not-an-id',
        'stube:files:file',
        'stube:files:file:${'x' * 300}',
        '/files/file/$fileId',
        {'type': 'files/file'},
        {'id': 7},
        [fileId],
      ]) {
        open(id, object);
        await settle();
        expect(
          reply('{"id":$id}'),
          contains('"invalid-argument"'),
          reason: '$object',
        );
        id++;
      }

      expect(asked, isEmpty);
      expect(navigations, isEmpty);
      expect(routes(), isEmpty);
    });

    test('an_open_before_the_module_mounted_is_refused', () async {
      final asked = <List<String>>[];
      final host = make(
        resolve: (ids) async {
          asked.add(ids);
          return [file()];
        },
      );
      await host.open();
      await settle();

      open(1, fileId);
      await settle();

      expect(reply('{"id":1}'), contains('"out-of-order"'));
      expect(asked, isEmpty);
      expect(navigations, isEmpty);
    });

    test('an_open_without_a_resolver_answers_unavailable', () async {
      final host = make();
      await mount(host);

      open(3, fileId);
      await settle();

      expect(reply('{"id":3}'), contains('"unavailable"'));
      expect(host.unavailableServices, {'objects.open': 1});
      expect(navigations, isEmpty);
    });

    test('a_lookup_that_ends_after_the_session_ended_opens_nothing', () async {
      final answer = Completer<List<ObjectRef>>();
      final host = make(resolve: (ids) => answer.future);
      await mount(host);

      open(3, fileId);
      await settle();
      await handoff.end();
      await settle();
      answer.complete([file()]);
      await settle();

      expect(host.state, ModuleWebViewState.ended);
      expect(navigations, isEmpty);
      expect(routes(), isEmpty);
    });

    test('a_lookup_that_ends_after_dispose_opens_nothing', () async {
      final answer = Completer<List<ObjectRef>>();
      final host = make(resolve: (ids) => answer.future);
      await mount(host);

      open(3, fileId);
      await settle();
      host.dispose();
      answer.complete([file()]);
      await settle();

      expect(navigations, isEmpty);
      expect(routes(), isEmpty);
    });
  });

  group('objects.save', () {
    const fileId = 'stube:files:file:0190aa00-0000-7000-8000-000000000003';

    void saveRequest(int id, Object? object) => post({
      'id': id,
      'method': 'objects.save',
      'args': {'object': object},
    });

    test('a_save_takes_only_the_id', () async {
      final asked = <String>[];
      final host = make(
        save: (id) async {
          asked.add(id);
          return true;
        },
      );
      await mount(host);

      saveRequest(3, {
        'id': fileId,
        'title': 'passwd',
        'url': 'https://evil.test/x',
        'path': '/etc/passwd',
        'bytes': 'AAAA',
      });
      await settle();

      expect(asked, [fileId]);
      expect(
        reply('{"id":3}'),
        'window.__stubeBridgeReply(3, {"result":{"saved":true}})',
      );
      expect(host.unavailableServices, isEmpty);
    });

    test('a_cancelled_save_resolves_false', () async {
      final host = make(save: (id) async => false);
      await mount(host);

      saveRequest(3, fileId);
      await settle();

      expect(
        reply('{"id":3}'),
        'window.__stubeBridgeReply(3, {"result":{"saved":false}})',
      );
    });

    test('malformed_saves_never_reach_the_handler', () async {
      final asked = <String>[];
      final host = make(
        save: (id) async {
          asked.add(id);
          return true;
        },
      );
      await mount(host);

      final bad = <Object?>[
        null,
        7,
        'https://evil.test/x',
        '/etc/passwd',
        '../files/x',
        'stube:files:file:',
        '${fileId}x' * 40,
        {'url': fileId},
        [fileId],
      ];
      for (var i = 0; i < bad.length; i++) {
        saveRequest(10 + i, bad[i]);
      }
      await settle();

      expect(asked, isEmpty);
      for (var i = 0; i < bad.length; i++) {
        expect(reply('{"id":${10 + i}}'), contains('"invalid-argument"'));
      }
    });

    test('a_save_before_mount_is_refused', () async {
      final asked = <String>[];
      final host = make(
        save: (id) async {
          asked.add(id);
          return true;
        },
      );
      await host.open();
      await settle();

      saveRequest(1, fileId);
      await settle();

      expect(reply('{"id":1}'), contains('"out-of-order"'));
      expect(asked, isEmpty);
    });

    test('a_save_without_a_handler_answers_unavailable', () async {
      final host = make();
      await mount(host);

      saveRequest(3, fileId);
      await settle();

      expect(reply('{"id":3}'), contains('"unavailable"'));
      expect(host.unavailableServices, {'objects.save': 1});
    });

    test('a_refused_save_answers_without_its_detail', () async {
      final failures = <Object>[
        const ObjectNotFound(fileId),
        const ObjectNotSavable(fileId),
        StateError('secret path /private/var/x'),
      ];
      final host = make(save: (id) async => throw failures.removeAt(0));
      await mount(host);

      for (var i = 0; i < 3; i++) {
        saveRequest(10 + i, fileId);
        await settle();
      }

      expect(reply('{"id":10}'), contains('"not-found"'));
      expect(reply('{"id":11}'), contains('"unsupported"'));
      expect(reply('{"id":12}'), contains('"failed"'));
      expect(reply('{"id":12}'), isNot(contains('secret')));
    });

    test('a_second_save_while_one_is_open_is_refused', () async {
      final answer = Completer<bool>();
      final asked = <String>[];
      final host = make(
        save: (id) {
          asked.add(id);
          return answer.future;
        },
      );
      await mount(host);

      saveRequest(3, fileId);
      saveRequest(4, fileId);
      await settle();
      expect(reply('{"id":4}'), contains('"busy"'));
      answer.complete(true);
      await settle();
      saveRequest(5, fileId);
      await settle();

      expect(asked, [fileId, fileId]);
      expect(reply('{"id":3}'), contains('"saved":true'));
    });

    test(
      'a_save_that_ends_after_the_session_ended_tells_the_page_nothing',
      () async {
        final answer = Completer<bool>();
        final host = make(save: (id) => answer.future);
        await mount(host);

        saveRequest(3, fileId);
        await settle();
        await handoff.end();
        await settle();
        answer.complete(true);
        await settle();

        expect(host.state, ModuleWebViewState.ended);
        expect(
          page.scripts.where(
            (s) => s.startsWith('window.__stubeBridgeReply(3,'),
          ),
          isEmpty,
        );
      },
    );

    test('a_save_asked_after_dispose_reaches_nothing', () async {
      final asked = <String>[];
      final host = make(
        save: (id) async {
          asked.add(id);
          return true;
        },
      );
      await mount(host);
      host.dispose();

      saveRequest(3, fileId);
      await settle();

      expect(asked, isEmpty);
    });
  });

  group('objects.saveText', () {
    const fileId = 'stube:files:file:0190aa00-0000-7000-8000-000000000003';

    void saveRequest(int id, Object? object) => post({
      'id': id,
      'method': 'objects.save',
      'args': {'object': object},
    });

    void tableRequest(int id, Map<String, Object?> args) =>
        post({'id': id, 'method': 'objects.saveText', 'args': args});

    test('only_csv_text_is_accepted', () async {
      final asked = <(String, List<int>)>[];
      final host = make(
        saveText: ({required String name, required List<int> bytes}) async {
          asked.add((name, bytes));
          return true;
        },
      );
      await mount(host);

      for (final (i, args) in [
        (3, {'name': 'x.csv', 'type': 'text/plain', 'text': 'a'}),
        (4, {'name': 'x.csv', 'type': 'text/csv;charset=utf-8', 'text': 'a'}),
        (5, {'name': 'x.csv', 'text': 'a'}),
        (6, {'name': 'x.csv', 'type': 'text/csv', 'text': 'a\uD800b'}),
        (7, {'name': 'x.csv', 'type': 'text/csv', 'text': 7}),
      ]) {
        tableRequest(i, args.cast<String, Object?>());
      }
      await settle();

      for (var i = 3; i <= 7; i++) {
        expect(
          reply('{"id":$i}'),
          contains('"invalid-argument"'),
          reason: '$i',
        );
      }
      expect(asked, isEmpty);

      tableRequest(10, {
        'name': 'Paperwork.csv',
        'type': 'text/csv',
        'text': '\uFEFF"Name"\r\n',
        'path': '/etc/passwd',
        'bytes': 'AAAA',
      });
      await settle();

      expect(asked, hasLength(1));
      expect(asked.single.$1, 'Paperwork.csv');
      expect(asked.single.$2, utf8.encode('\uFEFF"Name"\r\n'));
      expect(
        reply('{"id":10}'),
        'window.__stubeBridgeReply(10, {"result":{"saved":true}})',
      );
    });

    test('a_table_over_the_limit_is_too_large', () async {
      final asked = <String>[];
      final host = make(
        saveText: ({required String name, required List<int> bytes}) async {
          asked.add(name);
          return true;
        },
      );
      await mount(host);

      tableRequest(3, {
        'name': 'Paperwork.csv',
        'type': 'text/csv',
        'text': 'x' * (1024 * 1024 + 1),
      });
      await settle();

      expect(reply('{"id":3}'), contains('"too-large"'));
      expect(asked, isEmpty);
    });

    test('a_large_table_is_answered_not_dropped', () async {
      final text = 'x' * (400 * 1024);
      final asked = <List<int>>[];
      final host = make(
        saveText: ({required String name, required List<int> bytes}) async {
          asked.add(bytes);
          return true;
        },
      );
      await mount(host);

      tableRequest(3, {
        'name': 'Paperwork.csv',
        'type': 'text/csv',
        'text': text,
      });
      await settle();

      expect(asked.single.length, 400 * 1024);
      expect(
        reply('{"id":3}'),
        'window.__stubeBridgeReply(3, {"result":{"saved":true}})',
      );
    });

    test('other_messages_keep_their_limit', () async {
      final toasts = <String>[];
      final host = make(onToast: (message, _) => toasts.add(message));
      await mount(host);

      post({
        'id': 9,
        'method': 'toast',
        'args': {'message': 'x' * (300 * 1024), 'kind': 'info'},
      });
      await settle();

      expect(
        page.scripts.any((s) => s.startsWith('window.__stubeBridgeReply(9,')),
        isFalse,
      );
      expect(toasts, isEmpty);
    });

    test('a_table_and_a_file_share_one_save', () async {
      final fileAnswer = Completer<bool>();
      final tableAnswer = Completer<bool>();
      final files = <String>[];
      final tables = <String>[];
      final host = make(
        save: (id) {
          files.add(id);
          return fileAnswer.future;
        },
        saveText: ({required String name, required List<int> bytes}) {
          tables.add(name);
          return tableAnswer.future;
        },
      );
      await mount(host);

      saveRequest(3, fileId);
      tableRequest(4, {
        'name': 'Paperwork.csv',
        'type': 'text/csv',
        'text': 'x',
      });
      await settle();
      expect(reply('{"id":4}'), contains('"busy"'));
      fileAnswer.complete(true);
      await settle();

      tableRequest(5, {
        'name': 'Paperwork.csv',
        'type': 'text/csv',
        'text': 'x',
      });
      saveRequest(6, fileId);
      await settle();
      expect(reply('{"id":6}'), contains('"busy"'));
      tableAnswer.complete(true);
      await settle();

      expect(files, [fileId]);
      expect(tables, ['Paperwork.csv']);
      expect(reply('{"id":3}'), contains('"saved":true'));
      expect(reply('{"id":5}'), contains('"saved":true'));
    });

    test('objects_save_still_takes_only_an_id', () async {
      final asked = <String>[];
      final host = make(
        save: (id) async {
          asked.add(id);
          return true;
        },
      );
      await mount(host);

      saveRequest(3, {
        'id': fileId,
        'name': 'Paperwork.csv',
        'type': 'text/csv',
        'text': 'x',
      });
      await settle();

      expect(asked, [fileId]);
      expect(
        reply('{"id":3}'),
        'window.__stubeBridgeReply(3, {"result":{"saved":true}})',
      );
    });

    test('a_table_before_mount_is_refused', () async {
      final asked = <String>[];
      final host = make(
        saveText: ({required String name, required List<int> bytes}) async {
          asked.add(name);
          return true;
        },
      );
      await host.open();
      await settle();

      tableRequest(1, {
        'name': 'Paperwork.csv',
        'type': 'text/csv',
        'text': 'x',
      });
      await settle();

      expect(reply('{"id":1}'), contains('"out-of-order"'));
      expect(asked, isEmpty);
    });

    test('a_table_without_a_handler_answers_unavailable', () async {
      final host = make();
      await mount(host);

      tableRequest(3, {
        'name': 'Paperwork.csv',
        'type': 'text/csv',
        'text': 'x',
      });
      await settle();

      expect(reply('{"id":3}'), contains('"unavailable"'));
      expect(host.unavailableServices, {'objects.saveText': 1});
    });

    test('a_failed_table_lets_the_next_save_work', () async {
      var attempts = 0;
      final host = make(
        saveText: ({required String name, required List<int> bytes}) async {
          attempts += 1;
          if (attempts == 1) throw StateError('dialog broke');
          return true;
        },
      );
      await mount(host);

      tableRequest(3, {
        'name': 'Paperwork.csv',
        'type': 'text/csv',
        'text': 'x',
      });
      await settle();
      expect(reply('{"id":3}'), contains('"failed"'));
      expect(reply('{"id":3}'), isNot(contains('dialog broke')));

      tableRequest(4, {
        'name': 'Paperwork.csv',
        'type': 'text/csv',
        'text': 'x',
      });
      await settle();

      expect(attempts, 2);
      expect(reply('{"id":4}'), contains('"saved":true'));
    });

    test(
      'a_table_that_ends_after_the_session_ended_tells_the_page_nothing',
      () async {
        final answer = Completer<bool>();
        final host = make(
          saveText: ({required String name, required List<int> bytes}) =>
              answer.future,
        );
        await mount(host);

        tableRequest(3, {
          'name': 'Paperwork.csv',
          'type': 'text/csv',
          'text': 'x',
        });
        await settle();
        await handoff.end();
        await settle();
        answer.complete(true);
        await settle();

        expect(host.state, ModuleWebViewState.ended);
        expect(
          page.scripts.where(
            (s) => s.startsWith('window.__stubeBridgeReply(3,'),
          ),
          isEmpty,
        );
      },
    );

    test('a_table_ending_after_page_close_reaches_nothing', () async {
      final answer = Completer<bool>();
      final host = make(
        saveText: ({required String name, required List<int> bytes}) =>
            answer.future,
      );
      await mount(host);

      tableRequest(3, {
        'name': 'Paperwork.csv',
        'type': 'text/csv',
        'text': 'x',
      });
      await settle();
      host.dispose();
      answer.complete(true);
      await settle();

      expect(
        page.scripts.where((s) => s.startsWith('window.__stubeBridgeReply(3,')),
        isEmpty,
      );
    });
  });

  test('bridge_progress_reaches_the_sink_with_a_valid_state', () async {
    final sink = _Sink();
    final host = make(progress: sink);
    await mount(host);

    // The bytes the real Files bundle posts (web/e2e/files.test.ts).
    post({
      'id': 3,
      'method': 'progress',
      'args': {
        'taskId': 'files-upload',
        'state': {
          'label': 'Uploading 2 files',
          'done': 2097152,
          'total': 4194304,
        },
      },
    });
    post({
      'id': 4,
      'method': 'progress',
      'args': {
        'taskId': 'files-upload',
        'state': {
          'label': 'Uploading 2 files',
          'done': 4194304,
          'total': 4194304,
        },
      },
    });
    post({
      'id': 5,
      'method': 'progress',
      'args': {'taskId': 'files-upload', 'state': null},
    });
    // A whole number a JSON number may carry as a double, and an unknown size.
    post({
      'id': 6,
      'method': 'progress',
      'args': {
        'taskId': 'scan',
        'state': {'label': 'Scanning', 'done': 3.0, 'total': null},
      },
    });
    await settle();

    expect(sink.calls, [
      'files-upload Uploading 2 files 2097152/4194304',
      'files-upload Uploading 2 files 4194304/4194304',
      'files-upload null',
      'scan Scanning 3/null',
    ]);
    for (var id = 3; id <= 6; id++) {
      expect(reply('{"id":$id}'), contains('"result":null'), reason: '$id');
    }
    expect(host.unavailableServices, isEmpty);
  });

  test('malformed_progress_is_refused_and_reaches_no_row', () async {
    final sink = _Sink();
    final host = make(progress: sink);
    await mount(host);

    Map<String, Object?> state(Object? done, Object? total) => {
      'taskId': 't',
      'state': {'label': 'Uploading', 'done': done, 'total': total},
    };
    final bad = <Map<String, Object?>>[
      {'taskId': '', 'state': null},
      {'taskId': 'x' * 129, 'state': null},
      {'taskId': 7, 'state': null},
      {'state': null},
      {'taskId': 't'},
      {'taskId': 't', 'state': 'half'},
      {'taskId': 't', 'state': <Object?>[]},
      {
        'taskId': 't',
        'state': {'label': '', 'done': 1, 'total': 2},
      },
      {
        'taskId': 't',
        'state': {'label': '  ', 'done': 1, 'total': 2},
      },
      {
        'taskId': 't',
        'state': {'label': 'x' * 201, 'done': 1, 'total': 2},
      },
      {
        'taskId': 't',
        'state': {'done': 1, 'total': 2},
      },
      state(-1, 2),
      state(0.5, 2),
      state('1', 2),
      state(null, 2),
      state(1, -2),
      state(1, 2.5),
      state(1, '2'),
      state(1e300, 2),
    ];
    for (var i = 0; i < bad.length; i++) {
      post({'id': 100 + i, 'method': 'progress', 'args': bad[i]});
    }
    await settle();

    expect(sink.calls, isEmpty);
    for (var i = 0; i < bad.length; i++) {
      expect(
        reply('{"id":${100 + i}}'),
        contains('"invalid-argument"'),
        reason: '${bad[i]}',
      );
    }
    expect(host.unavailableServices, isEmpty);
  });

  test('a_page_cannot_run_more_than_sixteen_tasks', () async {
    final sink = _Sink();
    final host = make(progress: sink);
    await mount(host);

    for (var i = 0; i < 17; i++) {
      post({
        'id': 100 + i,
        'method': 'progress',
        'args': {
          'taskId': 'task-$i',
          'state': {'label': 'Task $i', 'done': 1, 'total': 9},
        },
      });
    }
    // A running task still updates, and a task that ended makes room.
    post({
      'id': 200,
      'method': 'progress',
      'args': {
        'taskId': 'task-3',
        'state': {'label': 'Task 3', 'done': 2, 'total': 9},
      },
    });
    post({
      'id': 201,
      'method': 'progress',
      'args': {'taskId': 'task-4', 'state': null},
    });
    post({
      'id': 202,
      'method': 'progress',
      'args': {
        'taskId': 'task-16',
        'state': {'label': 'Task 16', 'done': 1, 'total': 9},
      },
    });
    await settle();

    expect(reply('{"id":116}'), contains('"invalid-argument"'));
    expect(reply('{"id":200}'), contains('"result":null'));
    expect(reply('{"id":202}'), contains('"result":null'));
    expect(sink.calls.where((c) => c.startsWith('task-16')), hasLength(1));
    expect(sink.calls, hasLength(19));
  });

  test('progress_before_the_session_is_checked_is_out_of_order', () async {
    final sink = _Sink();
    final host = make(progress: sink);
    await host.open();
    await settle();

    post({
      'id': 1,
      'method': 'progress',
      'args': {
        'taskId': 't',
        'state': {'label': 'Uploading', 'done': 1, 'total': 2},
      },
    });
    await settle();

    expect(sink.calls, isEmpty);
    expect(reply('{"id":1}'), contains('"out-of-order"'));
  });

  test('progress_without_a_sink_answers_unavailable', () async {
    final host = make();
    await mount(host);

    post({
      'id': 3,
      'method': 'progress',
      'args': {
        'taskId': 'files-upload',
        'state': {'label': 'Uploading', 'done': 1, 'total': 2},
      },
    });
    await settle();

    expect(reply('{"id":3}'), contains('"unavailable"'));
    expect(host.unavailableServices, {'progress': 1});
  });

  test('a_page_that_ends_leaves_no_rows', () async {
    final store = ModuleProgressStore(householdId: fixtureHouseholdId);
    addTearDown(store.dispose);
    final host = make(
      mountTimeout: const Duration(milliseconds: 20),
      progress: store.openSource(
        moduleId: 'files',
        householdId: fixtureHouseholdId,
      ),
    );
    await host.open();
    await settle();
    await verifySession();
    const upload = {
      'taskId': 'files-upload',
      'state': {'label': 'Uploading 1 file', 'done': 1, 'total': 4},
    };
    post({'id': 3, 'method': 'progress', 'args': upload});
    await settle();
    expect(store.entries.map((e) => e.label), ['Uploading 1 file']);

    // The page never mounts: the host fails and its page's rows go.
    await Future<void>.delayed(const Duration(milliseconds: 60));
    expect(host.state, ModuleWebViewState.failed);
    expect(store.entries, isEmpty);

    // The new page reports again; starting yet another page ends that row too.
    await host.retry();
    await settle();
    await verifySession();
    post({'id': 3, 'method': 'progress', 'args': upload});
    await settle();
    expect(store.entries, hasLength(1));
    await Future<void>.delayed(const Duration(milliseconds: 60));
    expect(store.entries, isEmpty);

    // A disposed host closes its sink: nothing arrives late.
    await host.retry();
    await settle();
    await verifySession();
    post({'id': 3, 'method': 'progress', 'args': upload});
    await settle();
    expect(store.entries, hasLength(1));
    host.dispose();
    expect(store.entries, isEmpty);
    post({'id': 4, 'method': 'progress', 'args': upload});
    await settle();
    expect(store.entries, isEmpty);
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

    await host.updateTheme(
      const HostTheme(scheme: 'dark', contrast: 'more', textScale: 1.5),
    );
    await host.routeChanged('/folder/x');
    await expectLater(host.routeChanged('/a/../b'), throwsArgumentError);

    expect(
      page.scripts,
      containsAllInOrder([
        'window.__stubeBridgePush("theme", {"scheme":"dark","contrast":"more","reducedMotion":false,"textScale":1.5})',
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
      expectedAccountId: fixtureAccountId,
      expectedHouseholdId: fixtureHouseholdId,
      openExternal: (_) async {},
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
      expectedAccountId: fixtureAccountId,
      expectedHouseholdId: fixtureHouseholdId,
      openExternal: (_) async {},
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

final class _Sink implements ModuleProgressSink {
  final calls = <String>[];

  @override
  void report(String taskId, TaskProgress? state) => calls.add(
    state == null
        ? '$taskId null'
        : '$taskId ${state.label} ${state.done}/${state.total}',
  );

  @override
  void clear() {}

  @override
  void close() {}
}
