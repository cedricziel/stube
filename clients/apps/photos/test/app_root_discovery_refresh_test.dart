// The app keeps the active server's discovery capabilities current
// (mobile-search-availability-refresh group 3, task 3.1): one coordinator, bound to the open
// account, refreshed when the app returns to the foreground.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/app_root.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';

import 'support/app_fixture.dart';

void main() {
  late Phone phone;
  late List<http.BaseRequest> discoveryGets;
  late DateTime clock;
  Completer<void>? gate;

  setUp(() async {
    phone = await Phone.create();
    discoveryGets = [];
    clock = DateTime.utc(2030, 1, 1);
    gate = null;
  });
  tearDown(() => phone.dispose());

  /// Only the refresh asks without following redirects; the registry's own fetch follows them.
  int refreshes() => discoveryGets.where((r) => !r.followRedirects).length;

  http.Client network() => MockClient((request) async {
    if (request.url.path != '/.well-known/stube') {
      return http.Response('', 404);
    }
    discoveryGets.add(request);
    await gate?.future;
    final origin = request.url.origin;
    return http.Response(
      jsonEncode({
        'name': 'Home',
        'version': '0.1.0',
        'modules': const <Object?>[],
        'links': {
          'openid-configuration': '$origin/.well-known/openid-configuration',
        },
        'search': {'source_types': const <Object?>[]},
      }),
      200,
      headers: {'content-type': 'application/json'},
    );
  });

  Future<AppRootState> pump(WidgetTester tester) async {
    await real(tester, () => phone.seed());
    await tester.pumpWidget(
      StubeApp(
        httpClient: network(),
        openStorage: phone.open,
        secrets: phone.secrets,
        lockTimeout: const Duration(milliseconds: 200),
        now: () => clock,
      ),
    );
    await settle(tester);
    return tester.state<AppRootState>(find.byType(AppRoot));
  }

  Future<void> foreground(WidgetTester tester) async {
    final binding = tester.binding;
    for (final state in [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.paused,
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      binding.handleAppLifecycleStateChanged(state);
    }
    await tester.pump();
  }

  final alex = accountKeyFor(Uri.parse(home), subject);

  testWidgets('launch_binds_the_restored_account_and_fetches_once', (
    tester,
  ) async {
    final state = await pump(tester);

    final snapshot = state.discovery!.snapshot;
    expect(
      snapshot.identity,
      DiscoveryIdentity(origin: Uri.parse(home), accountKey: alex),
    );
    expect(snapshot.status, DiscoveryStatus.succeeded);
    expect(snapshot.generation, 1);
    expect(snapshot.capability('search').confirmed, isTrue);
    expect(refreshes(), 1);
  });

  testWidgets(
    'a_foreground_return_starts_a_fresh_round_and_a_second_within_two_seconds_joins_it',
    (tester) async {
      final state = await pump(tester);
      expect(refreshes(), 1);

      clock = clock.add(const Duration(seconds: 5));
      gate = Completer<void>();
      await foreground(tester);
      await foreground(tester);

      expect(refreshes(), 2, reason: 'the second return joins the first');
      expect(state.discovery!.snapshot.status, DiscoveryStatus.pending);
      expect(state.discovery!.snapshot.generation, 1, reason: 'no new bind');

      gate!.complete();
      await tester.pump();
      expect(state.discovery!.snapshot.status, DiscoveryStatus.succeeded);
      expect(refreshes(), 2);
    },
  );

  testWidgets('no_listener_or_timer_survives_dispose', (tester) async {
    final state = await pump(tester);
    clock = clock.add(const Duration(seconds: 5));
    gate = Completer<void>();
    await foreground(tester);
    expect(state.discovery!.snapshot.status, DiscoveryStatus.pending);

    await tester.pumpWidget(const SizedBox());
    expect(
      tester.binding.removeObserver(state),
      isFalse,
      reason: 'dispose already removed the lifecycle observer',
    );
    final after = refreshes();
    gate!.complete();
    await foreground(tester);
    await tester.pump(const Duration(seconds: 16));

    expect(
      refreshes(),
      after,
      reason: 'a return after dispose reaches no listener',
    );
    expect(
      state.discovery!.snapshot.status,
      DiscoveryStatus.idle,
      reason: 'the round in flight was abandoned, not applied',
    );
  });

  testWidgets('only_the_first_restore_labels_the_launch', (tester) async {
    await real(tester, () => phone.seed());
    late _BusyOnce sessions;
    await tester.pumpWidget(
      StubeApp(
        httpClient: network(),
        openStorage: phone.open,
        secrets: phone.secrets,
        lockTimeout: const Duration(milliseconds: 200),
        createSessions: (base) => sessions = _BusyOnce(base, phone.secrets),
      ),
    );
    await settle(tester);
    final state = tester.state<AppRootState>(find.byType(AppRoot));
    expect(find.textContaining('Another task is using'), findsOneWidget);
    expect(state.lastDiscoveryTrigger, isNull, reason: 'nothing was bound');
    expect(refreshes(), 0);

    await tester.tap(find.widgetWithText(FilledButton, 'Try again'));
    await settle(
      tester,
      done: () => find.bySemanticsLabel('Account, Alex').evaluate().isNotEmpty,
    );

    expect(sessions.restores, 2);
    expect(
      state.lastDiscoveryTrigger,
      DiscoveryTrigger.accountChange,
      reason: 'the first restore found the storage busy; this one is a retry',
    );
    expect(refreshes(), 1);
  });
}

/// The first restore finds the storage busy, as when another task holds the accounts.
class _BusyOnce extends AccountSessions {
  _BusyOnce(Directory base, SecretStore secrets)
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
        restoreLockTimeout: const Duration(milliseconds: 60),
        storageLockTimeout: const Duration(milliseconds: 60),
      );

  var restores = 0;

  @override
  Future<RestoreResult> restore(List<Server> servers) => restores++ == 0
      ? Future.value(RestoreResult(storage: RestoreStorage.busy))
      : super.restore(servers);
}
