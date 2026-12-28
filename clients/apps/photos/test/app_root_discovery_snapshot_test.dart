// What a refresh may not do (mobile-search-availability-refresh group 3, task 3.2): the app's
// consumers read the refreshed snapshot, and a refresh never prompts, never writes the saved
// server and never adds or changes a screen, whatever the answer.

import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/app_root.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

const _other = 'https://other.example.org';

void main() {
  late Phone phone;
  late DateTime clock;
  late List<http.Request> asked;

  /// Answers the next discovery request; everything else is not found.
  late http.Response Function(http.Request request) discovery;

  http.Response json(Object body, [int status = 200]) => http.Response(
    jsonEncode(body),
    status,
    headers: {'content-type': 'application/json'},
  );

  Map<String, Object?> doc({
    String name = 'Home',
    String? publicUrl,
    String link = '$home/.well-known/openid-configuration',
    Map<String, Object?> extra = const {},
  }) => {
    'name': name,
    'version': '0.1.0',
    'public_url': ?publicUrl,
    'modules': const <Object?>[],
    'links': {'openid-configuration': link},
    ...extra,
  };

  setUp(() async {
    phone = await Phone.create();
    clock = DateTime.utc(2030, 1, 1);
    asked = [];
    discovery = (_) => json(doc());
  });
  tearDown(() => phone.dispose());

  Future<AppRootState> open(WidgetTester tester) async {
    await real(tester, phone.seed);
    await tester.pumpWidget(
      StubeApp(
        httpClient: MockClient((request) async {
          asked.add(request);
          return request.url.path == '/.well-known/stube'
              ? discovery(request)
              : http.Response('', 404);
        }),
        openStorage: phone.open,
        secrets: phone.secrets,
        lockTimeout: const Duration(milliseconds: 200),
        now: () => clock,
      ),
    );
    await settle(
      tester,
      done: () => find.bySemanticsLabel('Account, Alex').evaluate().isNotEmpty,
    );
    // A cold start has more to do after the account shows: it asks for its first token and loads
    // the Library, each on the app's own time. Wait for those, not for a while, so that what a
    // test compares or counts starts from a quiet app.
    final state = tester.state<AppRootState>(find.byType(AppRoot));
    await settleOrFail(
      tester,
      done: () =>
          state.discoveryView?.snapshot.status == DiscoveryStatus.succeeded &&
          asked.any((r) => r.url.path == '/oauth/token') &&
          find.byType(StubeLoading).evaluate().isEmpty,
      what: 'the first discovery, the start-up token refresh and the Library',
    );
    expect(state.discoveryView, isNotNull, reason: 'consumers can read it');
    return state;
  }

  Future<void> foreground(WidgetTester tester) async {
    clock = clock.add(const Duration(seconds: 5));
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
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
  }

  /// The requests for the server's discovery document: what a refresh is, apart from the app's
  /// own other traffic (a token, the Library) that comes and goes on its own time.
  int discoveryAsks() =>
      asked.where((r) => r.url.path == '/.well-known/stube').length;

  int refreshes() => asked
      .where((r) => r.url.path == '/.well-known/stube' && !r.followRedirects)
      .length;

  /// Everything the app keeps in its folder, with contents; lock files are the app's own churn.
  Map<String, String> saved() => {
    for (final entry in phone.files().entries)
      if (!entry.key.contains('/locks/')) entry.key: entry.value,
  };

  /// What is on screen and what could be above it, as one comparable string.
  String screen(WidgetTester tester) {
    final texts = [
      for (final text in tester.widgetList<Text>(find.byType(Text)))
        text.data ?? text.textSpan!.toPlainText(),
    ]..sort();
    final popup =
        find.byType(Dialog).evaluate().isNotEmpty ||
        find.byType(AlertDialog).evaluate().isNotEmpty ||
        find.byType(BottomSheet).evaluate().isNotEmpty ||
        find.byType(SnackBar).evaluate().isNotEmpty;
    final canPop = Navigator.of(tester.element(find.byType(Scaffold).first))
        .canPop();
    return 'texts=$texts screens=${tester.widgetList(find.byType(Scaffold)).length} '
        'popup=$popup canPop=$canPop';
  }

  testWidgets(
    'server_identity_changed_opens_no_prompt_saves_nothing_and_offers_nothing',
    (tester) async {
      final state = await open(tester);
      final view = state.discoveryView!;
      expect(view.snapshot.status, DiscoveryStatus.succeeded);
      expect(
        view.snapshot.capability('search').lastKnown,
        CapabilityKind.unsupported,
      );
      final before = screen(tester);
      final files = saved();
      final asks = discoveryAsks();

      discovery = (_) => json(
        doc(
          publicUrl: _other,
          extra: {
            'search': {'source_types': <Object?>[]},
          },
        ),
      );
      await foreground(tester);
      await settleOrFail(
        tester,
        done: () =>
            view.snapshot.status == DiscoveryStatus.failed &&
            find.byType(StubeLoading).evaluate().isEmpty,
        what: 'the refresh to fail and the Library to settle',
      );

      expect(
        view.snapshot.failure,
        DiscoveryFailureReason.serverIdentityChanged,
      );
      final search = view.snapshot.capability('search');
      expect(search.kind, CapabilityKind.failed);
      expect(search.offered, isFalse, reason: 'never newly offered');
      expect(search.confirmed, isFalse);
      expect(
        discoveryAsks(),
        asks + 1,
        reason: 'one request, no metadata fetch',
      );
      expect(asked.where((r) => r.url.path.contains('openid')), isEmpty);
      expect(screen(tester), before, reason: 'no prompt, route or change');
      expect(saved(), files, reason: 'nothing was written');
    },
  );

  testWidgets('a_refresh_never_changes_the_saved_server', (tester) async {
    final state = await open(tester);
    final view = state.discoveryView!;
    final files = saved();
    expect(files.keys.any((k) => k.endsWith('servers.json')), isTrue);

    discovery = (_) => json(
      doc(
        name: 'Renamed',
        extra: {
          'version': '9.9.9',
          'search': {
            'source_types': <Object?>['photos/asset'],
          },
        },
      ),
    );
    await foreground(tester);
    await settle(
      tester,
      done: () => view.snapshot.capability('search').confirmed,
    );

    expect(view.snapshot.status, DiscoveryStatus.succeeded);
    expect(refreshes(), 2, reason: 'launch and the foreground');
    expect(saved(), files, reason: 'name, version and links stay as saved');
    expect(
      asked.where(
        (r) => r.followRedirects && r.url.path == '/.well-known/stube',
      ),
      isEmpty,
      reason: 'nothing went through registry.add',
    );
  });

  testWidgets(
    'a_failed_refresh_shows_no_new_screen_and_changes_no_existing_one',
    (tester) async {
      final state = await open(tester);
      final view = state.discoveryView!;
      final before = screen(tester);
      final files = saved();
      final cases = <(http.Response, DiscoveryFailureReason)>[
        (http.Response('', 500), DiscoveryFailureReason.unreachable),
        (http.Response('', 404), DiscoveryFailureReason.notAStubeDocument),
        (http.Response('', 403), DiscoveryFailureReason.unexpectedStatus),
        (
          http.Response('', 302, headers: {'location': '$home/elsewhere'}),
          DiscoveryFailureReason.redirected,
        ),
        (
          http.Response('', 429, headers: {'retry-after': '5'}),
          DiscoveryFailureReason.rateLimited,
        ),
      ];

      var sent = refreshes();
      for (final (answer, reason) in cases) {
        discovery = (_) => answer;
        await foreground(tester);
        // This case's own answer, not the last case's: the status stays `failed` between them.
        await settleOrFail(
          tester,
          done: () =>
              view.snapshot.status == DiscoveryStatus.failed &&
              view.snapshot.failure == reason &&
              find.byType(StubeLoading).evaluate().isEmpty,
          what: 'the refresh to fail with $reason and the Library to settle',
        );
        sent++;
        expect(view.snapshot.failure, reason);
        expect(refreshes(), sent, reason: 'one request for $reason');
        expect(view.snapshot.capability('search').offered, isFalse);
        expect(screen(tester), before, reason: 'no screen for $reason');
        expect(saved(), files, reason: 'nothing written for $reason');
        clock = clock.add(const Duration(minutes: 11));
      }
    },
  );
}
