// Household Tables G7 live proof: the mounted TablesModule editor runs in Hub against a
// disposable server, coordinated by web_owner_hub_editor_inventory_round_trip.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/native_module_context.dart';
import 'package:general/modules/tables.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_module/stube_module.dart'
    show
        ModuleInfo,
        ObjectRef,
        StubeClient,
        ThemeContrast,
        ThemeScheme,
        ThemeState,
        ToastKind,
        readMySession;
import 'package:stube_ui/stube_ui.dart';

import 'support/fixture.dart' show real, settleOrFail;
import 'support/page_bar.dart';

void main() {
  final livePath = Platform.environment['STUBE_LIVE'];
  final signalsDir = Platform.environment['STUBE_TABLES_HUB_SIGNALS'];

  testWidgets('hub_editor_live_inventory_round_trip', (tester) async {
    // The test binding answers every HTTP request with 400 unless real networking is allowed.
    HttpOverrides.global = null;
    final live =
        jsonDecode(File(livePath!).readAsStringSync()) as Map<String, dynamic>;
    final other = live['other'] as Map<String, dynamic>;
    final hub = other['hub'] as Map<String, dynamic>;
    final session = other['session'] as Map<String, dynamic>;
    final token = hub['access_token'] as String;
    final transport = http.Client();
    addTearDown(transport.close);
    final api = StubeClient(
      baseUrl: Uri.parse(live['origin'] as String),
      httpClient: transport,
      bearerToken: () => token,
    );
    final mine = await real(tester, () => readMySession(api));
    final info = HubNativeContext.sessionFrom(
      mine,
      displayName: session['display_name'] as String,
      locale: 'en',
    );

    void signal(String name) =>
        File('$signalsDir/$name').writeAsStringSync('go');

    Future<void> waitSignal(
      String name, {
      Duration timeout = const Duration(seconds: 45),
    }) async {
      final file = File('$signalsDir/$name');
      final clock = Stopwatch()..start();
      while (!file.existsSync()) {
        if (clock.elapsed > timeout) {
          fail('timed out after ${timeout.inSeconds} s waiting for $name');
        }
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 50)),
        );
        await tester.pump(const Duration(milliseconds: 50));
      }
    }

    HubNativeContext moduleContext() => HubNativeContext(
      module: const ModuleInfo(id: 'tables', version: '0.1.0'),
      session: info,
      api: api,
      resolve: _none,
      showToast: _toast,
      progressSink: null,
      theme: const ThemeState(
        scheme: ThemeScheme.light,
        contrast: ThemeContrast.normal,
        reducedMotion: false,
      ),
    );

    Widget host(HubNativeContext context) => MaterialApp(
      theme: StubeTheme.light(),
      home: StubeLanguageScope(
        language: StubeLanguage.english,
        chosen: StubeLanguage.english,
        child: StubeTranslated(
          child: Scaffold(
            body: Builder(
              builder: (buildContext) =>
                  const TablesModule().build(buildContext, context),
            ),
          ),
        ),
      ),
    );

    Finder field(String label) => find.widgetWithText(TextField, label);

    Future<void> tapText(
      WidgetTester tester,
      String text, {
      bool last = false,
    }) async {
      await showBarAction(tester, text);
      final finder = find.text(text);
      expect(finder, findsWidgets, reason: 'missing text: $text');
      final target = last ? finder.last : finder.first;
      await tester.ensureVisible(target);
      await tester.tap(target);
      await tester.pump();
    }

    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);

    await tester.pumpWidget(host(moduleContext()));
    await settleOrFail(
      tester,
      done: () => find.text('Household inventory').evaluate().isNotEmpty,
      what: 'Hub discovery lists the shared inventory',
    );
    await tapText(tester, 'Household inventory');
    await settleOrFail(
      tester,
      done: () => find.text('No rows yet').evaluate().isNotEmpty,
      what: 'empty Hub inventory grid',
    );
    expect(barOffers('Share'), isFalse, reason: 'grants are owner-only');
    expect(find.text('Columns'), findsNothing, reason: 'schema is owner-only');

    // Robin adds Drill in the real mounted TablesModule editor.
    await tapText(tester, 'New row');
    await settleOrFail(
      tester,
      done: () => find.text('Add row').evaluate().isNotEmpty,
      what: 'Hub row editor',
    );
    await tester.enterText(field('Name'), 'Drill');
    await tester.enterText(field('Price'), '12.30');
    await tester.enterText(field('Bought'), '2027-01-05');
    await tester.enterText(field('Location'), 'Garage');
    await tapText(tester, 'Yes');
    await tapText(tester, 'Add row');
    await settleOrFail(
      tester,
      done: () =>
          find.text('Add row').evaluate().isEmpty &&
          find.text('Drill').evaluate().isNotEmpty,
      what: 'Hub-created Drill row',
    );
    signal('hub-added');

    // The owner renamed Price to Cost, edited it and cleared Bought in web.
    await waitSignal('web-edited');
    await tapText(tester, 'Refresh');
    await settleOrFail(
      tester,
      done: () => find.textContaining('Cost: 15.50').evaluate().isNotEmpty,
      what: 'updated cost in Hub',
    );
    expect(find.textContaining('Bought:'), findsNothing);
    await tapText(tester, 'Drill');
    await settleOrFail(
      tester,
      done: () =>
          find.text('Row details').evaluate().isNotEmpty &&
          field('Cost').evaluate().isNotEmpty,
      what: 'Hub row details after web edit',
    );
    expect(tester.widget<TextField>(field('Cost')).controller!.text, '15.50');
    expect(tester.widget<TextField>(field('Bought')).controller!.text, '');
    expect(
      tester.widget<TextField>(field('Location')).controller!.text,
      'Garage',
    );
    await tapText(tester, 'Cancel');
    await settleOrFail(
      tester,
      done: () => find.text('Row details').evaluate().isEmpty,
      what: 'closed Hub row editor',
    );
    signal('hub-edit-verified');

    // The owner deletes Drill in web; Hub removes it on refresh.
    await waitSignal('web-deleted');
    await tapText(tester, 'Refresh');
    await settleOrFail(
      tester,
      done: () =>
          find.text('Drill').evaluate().isEmpty &&
          find.text('Saw').evaluate().isNotEmpty,
      what: 'Hub grid after row deletion',
    );
    signal('hub-delete-verified');

    // After the owner downgrades Robin to reader, the still-open editor's save shows 403.
    await waitSignal('downgraded');
    await tapText(tester, 'Saw');
    await settleOrFail(
      tester,
      done: () => find.text('Row details').evaluate().isNotEmpty,
      what: 'Saw row editor before downgrade refresh',
    );
    await tester.enterText(field('Name'), 'Changed by reader');
    await tapText(tester, 'Save', last: true);
    await settleOrFail(
      tester,
      done: () => find.text('Forbidden').evaluate().isNotEmpty,
      what: 'visible forbidden 403 in Hub',
    );
    expect(find.text('Saw'), findsNothing);
    expect(find.text('Changed by reader'), findsNothing);
    signal('hub-403-visible');

    // A fresh Hub mount as the reader shows the grid until the owner revokes and refresh clears it.
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpWidget(host(moduleContext()));
    await settleOrFail(
      tester,
      done: () => find.text('Household inventory').evaluate().isNotEmpty,
      what: 'reader Hub discovery',
    );
    expect(find.text('Reader'), findsWidgets);
    await tapText(tester, 'Household inventory');
    await settleOrFail(
      tester,
      done: () => find.text('Saw').evaluate().isNotEmpty,
      what: 'reader Hub grid',
    );
    expect(find.text('New row'), findsNothing, reason: 'reader is read-only');
    signal('reader-grid-open');
    await waitSignal('revoked');
    await tapText(tester, 'Refresh');
    await settleOrFail(
      tester,
      done: () =>
          find.text('Not found').evaluate().isNotEmpty &&
          find.text('Saw').evaluate().isEmpty,
      what: 'Hub cleared revoked table',
    );
    signal('hub-revoke-verified');
  }, skip: livePath == null || signalsDir == null);
}

Future<List<ObjectRef>> _none(List<String> ids) async => const [];
void _toast(String message, ToastKind kind) {}
