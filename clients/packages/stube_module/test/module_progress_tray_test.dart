// The composition General mounts (mobile-apps task 24.3b.3), with a fake webview and the
// messages the real Files bundle posts (web/e2e/files.test.ts).
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:stube_ui/stube_ui.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'support/host_webview_platform.dart';
import 'support/manifest_fixtures.dart';

/// What General puts above its navigation: the household's rows, drawn by the shared tray.
class _ProgressTray extends StatelessWidget {
  const _ProgressTray(this.store);

  final ModuleProgressStore store;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: store,
    builder: (context, _) => StubeProgressTray(
      label: 'Tasks in progress',
      rows: [
        for (final entry in store.entries)
          StubeProgressRow(
            key: ValueKey((entry.moduleId, entry.taskId)),
            label: entry.label,
            done: entry.done,
            total: entry.total,
          ),
      ],
    ),
  );
}

/// Two destinations; the Files host and the store live above them, as in the app.
class _Shell extends StatefulWidget {
  const _Shell({
    required this.host,
    required this.controller,
    required this.store,
  });

  final ModuleWebViewHost host;
  final WebViewController controller;
  final ModuleProgressStore store;

  @override
  State<_Shell> createState() => _ShellState();
}

class _ShellState extends State<_Shell> {
  var _tab = 'files';

  @override
  Widget build(BuildContext context) => Scaffold(
    body: Column(
      children: [
        Expanded(
          child: _tab == 'files'
              ? ModuleWebViewHostView(
                  host: widget.host,
                  controller: widget.controller,
                  statusBuilder: (context, state, code, retry) =>
                      const SizedBox.shrink(),
                )
              : const Center(child: Text('Photos page')),
        ),
        _ProgressTray(widget.store),
      ],
    ),
    bottomNavigationBar: Row(
      children: [
        TextButton(
          onPressed: () => setState(() => _tab = 'files'),
          child: const Text('Files'),
        ),
        TextButton(
          onPressed: () => setState(() => _tab = 'photos'),
          child: const Text('Photos'),
        ),
      ],
    ),
  );
}

void main() {
  final origin = Uri.parse('https://home.example.test');
  const doneUrl = 'https://home.example.test/bff/handoff/done';
  const upload = 'files-upload';

  late HostWebViewPlatform platform;
  late HostController page;
  late WebViewController controller;
  late ModuleWebViewHandoff handoff;
  late ModuleProgressStore store;
  late ModuleWebViewHost host;
  late bool hostDisposed;

  ModuleWebViewHost newHost(ModuleProgressStore into) => ModuleWebViewHost(
    moduleId: 'files',
    expectedAccountId: fixtureAccountId,
    expectedHouseholdId: fixtureHouseholdId,
    origin: origin,
    controller: controller,
    handoff: handoff,
    readManifest: () async => {
      ...manifestJson([manifestModule('files', bundleContract: '^1.1')]),
      'import_map': {
        'imports': {'svelte': '/assets/rt/svelte-abc.js'},
      },
    },
    assets: HostPageAssets(
      template: File('assets/host/host.html').readAsStringSync(),
      bridge: File('assets/host/host.js').readAsStringSync(),
    ),
    onNavigate: (_, {required replace}) {},
    openExternal: (_) async {},
    progress: into.openSource(
      moduleId: 'files',
      householdId: fixtureHouseholdId,
    ),
  );

  setUp(() {
    platform = HostWebViewPlatform();
    WebViewPlatform.instance = platform;
    controller = WebViewController();
    page = platform.controllers.single as HostController;
    page.onLoad = (_) async {
      await page.delegate.navigate(doneUrl);
      page.delegate.onPageFinished!(doneUrl);
    };
    handoff = ModuleWebViewHandoff(
      origin: origin,
      codes: _Codes(),
      controller: controller,
      cookies: _Cookies(),
    );
    store = ModuleProgressStore(householdId: fixtureHouseholdId);
    host = newHost(store);
    hostDisposed = false;
  });

  tearDown(() {
    if (!hostDisposed) host.dispose();
    store.dispose();
    handoff.dispose();
  });

  void post(String method, Map<String, Object?> args, {int id = 1}) =>
      page.post(
        bridgeChannelName,
        jsonEncode({'id': id, 'method': method, 'args': args}),
      );

  /// What the page does once the app opened the module: verify, then mount.
  Future<void> mountModule(WidgetTester tester) async {
    await tester.runAsync(() async {
      await host.open();
      await Future<void>.delayed(Duration.zero);
    });
    post('session.verify', {
      'accountId': fixtureAccountId,
      'householdId': fixtureHouseholdId,
    });
    post('ready', {'route': '/'}, id: 2);
    await tester.pump();
  }

  /// Files' queue reports bytes; `total` is the whole batch.
  void filesProgress(int? done, {int total = 4194304, String? label}) =>
      post('progress', {
        'taskId': upload,
        'state': done == null
            ? null
            : {
                'label': label ?? 'Uploading 2 files',
                'done': done,
                'total': total,
              },
      }, id: 3);

  Widget app(Widget home) => MaterialApp(theme: StubeTheme.light(), home: home);

  Widget shell() =>
      app(_Shell(host: host, controller: controller, store: store));

  testWidgets(
    'simulated_files_upload_shows_in_the_tray_and_leaves_with_the_task',
    (tester) async {
      final semantics = tester.ensureSemantics();
      await tester.pumpWidget(shell());
      await mountModule(tester);
      expect(find.byType(StubeProgressRow), findsNothing);

      filesProgress(0);
      await tester.pump();
      expect(find.text('Uploading 2 files'), findsOneWidget);
      expect(find.text('0%'), findsOneWidget);

      filesProgress(2097152);
      await tester.pump();
      expect(find.text('50%'), findsOneWidget);
      // The row is one node: what is uploading and how far, not two texts to put together.
      expect(
        tester.getSemantics(find.byType(StubeProgressRow)),
        isSemantics(label: 'Uploading 2 files', value: '50%'),
      );
      expect(
        tester
            .widget<LinearProgressIndicator>(
              find.byType(LinearProgressIndicator),
            )
            .value,
        0.5,
      );

      // Leaving the module does not end the upload: the row stays above the navigation.
      await tester.tap(find.text('Photos'));
      await tester.pump();
      expect(find.text('Photos page'), findsOneWidget);
      expect(find.byKey(const ValueKey('fake-webview')), findsNothing);
      expect(find.text('Uploading 2 files'), findsOneWidget);
      filesProgress(3145728, label: 'Uploading 3 files');
      await tester.pump();
      expect(find.text('Uploading 3 files'), findsOneWidget);
      expect(find.text('75%'), findsOneWidget);

      // Files reports `null` when its queue empties.
      filesProgress(null);
      await tester.pump();
      expect(find.byType(StubeProgressRow), findsNothing);
      expect(find.byType(StubeProgressTray), findsOneWidget);
      semantics.dispose();
    },
  );

  testWidgets('a_finished_upload_that_never_reports_null_leaves_no_full_bar', (
    tester,
  ) async {
    await tester.pumpWidget(shell());
    await mountModule(tester);

    filesProgress(1048576);
    await tester.pump();
    expect(find.byType(StubeProgressRow), findsOneWidget);

    filesProgress(4194304);
    await tester.pump();

    expect(find.byType(StubeProgressRow), findsNothing);
  });

  testWidgets('a_task_of_unknown_size_shows_an_indeterminate_bar', (
    tester,
  ) async {
    await tester.pumpWidget(shell());
    await mountModule(tester);

    post('progress', {
      'taskId': 'index',
      'state': {'label': 'Indexing', 'done': 12, 'total': null},
    }, id: 4);
    await tester.pump();

    expect(
      tester
          .widget<LinearProgressIndicator>(find.byType(LinearProgressIndicator))
          .value,
      isNull,
    );
    expect(find.textContaining('%'), findsNothing);
  });

  testWidgets('webview_dispose_removes_its_rows_from_the_tray', (tester) async {
    await tester.pumpWidget(shell());
    await mountModule(tester);
    filesProgress(1048576);
    await tester.pump();
    expect(find.text('Uploading 2 files'), findsOneWidget);

    // The webview is destroyed (the household is left or the app signs out): its view goes first.
    await tester.pumpWidget(app(_ProgressTray(store)));
    host.dispose();
    hostDisposed = true;
    await tester.pump();

    expect(find.byType(StubeProgressRow), findsNothing);
    // Nothing the destroyed page posts brings the row back.
    filesProgress(2097152);
    await tester.pump();
    expect(find.byType(StubeProgressRow), findsNothing);
  });

  testWidgets(
    'a_new_households_store_starts_empty_and_the_old_one_shows_nothing',
    (tester) async {
      await tester.pumpWidget(shell());
      await mountModule(tester);
      filesProgress(1048576);
      await tester.pump();
      expect(find.byType(StubeProgressRow), findsOneWidget);

      // A household switch: the old store and host go, a new store is built.
      final old = store;
      store = ModuleProgressStore(
        householdId:
            'stube:core:household:0190c1c2-0000-7000-8000-000000000009',
      );
      await tester.pumpWidget(app(_ProgressTray(store)));
      old.dispose();

      expect(find.byType(StubeProgressRow), findsNothing);
      expect(
        () => store.openSource(
          moduleId: 'files',
          householdId: fixtureHouseholdId,
        ),
        throwsArgumentError,
      );
      // The old page still posting reaches a store that is gone.
      filesProgress(2097152);
      await tester.pump();
      expect(find.byType(StubeProgressRow), findsNothing);
    },
  );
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
