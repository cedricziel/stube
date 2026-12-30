// The app keeps the active server's discovery capabilities current
// (mobile-search-availability-refresh group 3, task 3.1): one coordinator, bound to the open
// account, refreshed when the app returns to the foreground.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/app_root.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart' show shownAddress;

import 'support/app_fixture.dart';
import 'support/identity_fixture.dart';

const _second = 'https://second.example.org';
const _moved = 'https://moved.example.org';

/// A server for every origin that counts what asks for discovery, can hold one origin's refresh
/// back and, when told, refuses the library's data with a 401 so the person must sign in again.
class _Net extends http.BaseClient {
  _Net(this.identity);

  final FakeServer identity;
  final discovery = <http.BaseRequest>[];
  final holds = <String, Completer<void>>{};
  var libraryUnauthorized = false;

  /// When set, the saved [home] says it now lives here, as a server that moved does.
  String? claim;

  /// Only the refresh asks without following redirects; the registry's own fetch follows them.
  Iterable<http.BaseRequest> refreshes([String? origin]) => discovery.where(
    (r) => !r.followRedirects && (origin == null || r.url.origin == origin),
  );

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final path = request.url.path;
    if (path == '/.well-known/stube') {
      discovery.add(request);
      if (!request.followRedirects) await holds[request.url.origin]?.future;
      if (claim != null && request.url.origin == home) {
        return _reply(200, {
          'name': 'Home',
          'version': '0.1.0',
          'public_url': claim,
          'modules': const <Object?>[],
          'links': {
            'openid-configuration': '$home/.well-known/openid-configuration',
          },
        });
      }
    }
    if (libraryUnauthorized && path == '/api/photos/v1/timeline/buckets') {
      return _reply(401, {'type': 'urn:stube:problem:unauthenticated'});
    }
    if (request is http.Request &&
        path == '/oauth/token' &&
        request.bodyFields['grant_type'] == 'refresh_token') {
      return _reply(400, {'error': 'invalid_grant'});
    }
    return identity.client.send(request);
  }

  http.StreamedResponse _reply(int status, Object body) =>
      http.StreamedResponse(
        Stream.value(utf8.encode(jsonEncode(body))),
        status,
        headers: {'content-type': 'application/json'},
      );
}

final _shownMoved = _moved.replaceFirst('https://', '');
final _shownSecond = _second.replaceFirst('https://', '');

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
    // `settle` gives up quietly after about two real seconds, which a slow start (opening the
    // storage, restoring the account) can exceed; wait for what the tests rely on instead: the
    // launch round was sent and, unless the test holds it back with [gate], has been answered.
    AppRootState? root() => find.byType(AppRoot).evaluate().isEmpty
        ? null
        : tester.state<AppRootState>(find.byType(AppRoot));
    await settleOrFail(
      tester,
      what: 'the launch discovery round',
      done: () {
        final discovery = root()?.discovery;
        if (discovery == null || refreshes() == 0) return false;
        return gate != null ||
            discovery.snapshot.status != DiscoveryStatus.pending;
      },
    );
    return root()!;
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

  testWidgets('a_launch_round_held_back_is_pending_and_counted_once', (
    tester,
  ) async {
    gate = Completer<void>();
    final state = await pump(tester);

    expect(refreshes(), 1);
    expect(state.discovery!.snapshot.status, DiscoveryStatus.pending);
    expect(state.discovery!.snapshot.generation, 1);

    gate!.complete();
    await settleOrFail(
      tester,
      what: 'the held launch round to be answered',
      done: () => state.discovery!.snapshot.status == DiscoveryStatus.succeeded,
    );
    expect(refreshes(), 1, reason: 'answering it asks nothing more');
  });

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

  group('account changes', () {
    late JsonWebKey key;
    late FakeBrowser browser;
    late _Net net;

    setUpAll(() => key = JsonWebKey.generate('RS256', keyBitLength: 2048));
    setUp(() {
      browser = FakeBrowser();
      net = _Net(FakeServer(key)..browser = browser);
    });

    Future<void> settleFrames(WidgetTester tester) async {
      for (var i = 0; i < 8; i++) {
        await tester.pump(const Duration(milliseconds: 250));
      }
    }

    bool shows(String who) =>
        find.bySemanticsLabel('Account, $who').evaluate().isNotEmpty;

    Future<AppRootState> open(
      WidgetTester tester, {
      bool bea = false,
      bool forgetSelection = false,
    }) async {
      platform(TargetPlatform.android);
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final fixed = <AccountSession>[];
      await real(tester, () async {
        fixed.add(
          (await phone.seed(servers: [serverAt(home), serverAt(_second)]))!,
        );
        if (bea) {
          final adopted = await phone.sessions().adopt(
            serverAt(_second),
            signedIn(account: 'stube:identity:account:bea', name: 'Bea'),
          );
          fixed.add((adopted as SessionAdopted).session);
        }
      });
      await tester.pumpWidget(
        StubeApp(
          httpClient: net,
          browser: browser,
          openStorage: phone.open,
          secrets: phone.secrets,
          lockTimeout: const Duration(milliseconds: 200),
          now: () => clock,
          createSessions: bea
              ? (base) => _Fixed(base, phone.secrets, fixed)
              : null,
        ),
      );
      await settle(tester, done: () => shows('Alex'));
      return tester.state<AppRootState>(find.byType(AppRoot));
    }

    testWidgets(
      'selecting_another_account_binds_it_and_discards_the_old_reply',
      (tester) async {
        net.holds[home] = Completer<void>();
        final state = await open(tester, bea: true);
        expect(state.discovery!.snapshot.status, DiscoveryStatus.pending);
        final events = <DiscoverySnapshot>[];
        final listening = state.discovery!.snapshots.listen(events.add);
        addTearDown(listening.cancel);

        await tester.tap(find.byTooltip('Account'));
        await settleFrames(tester);
        await tester.tap(
          find.byKey(ValueKey<String>('photos-account:Bea on $_shownSecond')),
        );
        await settle(tester, done: () => shows('Bea'));
        await elapse(tester);

        final bea = accountKeyFor(
          Uri.parse(_second),
          'stube:identity:account:bea',
        );
        final snapshot = state.discovery!.snapshot;
        expect(
          snapshot.identity,
          DiscoveryIdentity(origin: Uri.parse(_second), accountKey: bea),
        );
        expect(snapshot.generation, 2);
        expect(snapshot.status, DiscoveryStatus.succeeded);
        expect(net.refreshes().map((r) => r.url.origin), [home, _second]);

        final before = events.length;
        net.holds[home]!.complete();
        await elapse(tester);
        expect(events.length, before, reason: 'the old reply changes nothing');
        expect(state.discovery!.snapshot.identity!.accountKey, bea);
      },
    );

    testWidgets('reauthentication_starts_a_new_generation', (tester) async {
      net.libraryUnauthorized = true;
      final state = await open(tester);
      await settle(
        tester,
        done: () => find.text('Sign in again').evaluate().isNotEmpty,
      );
      final first = state.discovery!.snapshot;
      expect(first.generation, 1);

      browser.answer = FakeBrowser.approveOwn;
      await tester.tap(find.text('Sign in again'));
      await settleFrames(tester);
      // The library's own refresh, started by the 401, may still hold the account's lock when the
      // person taps: the app says another task is signing in and to try again in a moment, and
      // they do.
      for (var attempt = 0; attempt < 5; attempt++) {
        await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
        await settle(
          tester,
          done: () =>
              state.discovery!.snapshot.generation == 2 ||
              find
                  .textContaining('Try again in a moment')
                  .evaluate()
                  .isNotEmpty,
        );
        if (state.discovery!.snapshot.generation == 2) break;
      }
      await settleOrFail(
        tester,
        done: () => state.discovery!.snapshot.generation == 2,
        what: 'the second discovery generation',
      );
      await elapse(tester);

      final next = state.discovery!.snapshot;
      expect(next.generation, 2);
      expect(state.lastDiscoveryTrigger, DiscoveryTrigger.sessionReplacement);
      expect(next.identity, first.identity, reason: 'the same account');
      expect(next.status, DiscoveryStatus.succeeded);
      expect(net.refreshes(), hasLength(2));
    });

    testWidgets('a_sign_in_after_a_signed_out_launch_is_an_account_change', (
      tester,
    ) async {
      await real(tester, () => phone.seed(signIn: false));
      phone.accountsSelectionFile.writeAsStringSync(
        jsonEncode({'account': null, 'pendingServer': home}),
      );
      await tester.pumpWidget(
        StubeApp(
          httpClient: net,
          browser: browser,
          openStorage: phone.open,
          secrets: phone.secrets,
          lockTimeout: const Duration(milliseconds: 200),
        ),
      );
      await settle(tester);
      final state = tester.state<AppRootState>(find.byType(AppRoot));
      expect(
        find.text('Sign in to ${shownAddress(Uri.parse(home))}'),
        findsOneWidget,
      );
      expect(state.discovery!.snapshot.status, DiscoveryStatus.idle);
      expect(net.discovery, isEmpty, reason: 'nobody is signed in');

      await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
      await settle(tester, done: () => shows('Alex'));
      await elapse(tester);

      expect(
        state.lastDiscoveryTrigger,
        DiscoveryTrigger.accountChange,
        reason: 'the first restore was the launch, and it found nobody',
      );
      expect(state.discovery!.snapshot.status, DiscoveryStatus.succeeded);
      expect(net.refreshes(home), hasLength(1));
    });

    testWidgets('sign_out_unbinds_and_sends_nothing', (tester) async {
      final state = await open(tester);
      expect(state.discovery!.snapshot.status, DiscoveryStatus.succeeded);

      await tester.tap(find.byTooltip('Account'));
      await settleFrames(tester);
      await tester.tap(find.widgetWithText(ListTile, 'Sign out'));
      await settleFrames(tester);
      await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
      await settleOrFail(
        tester,
        done: () =>
            find.widgetWithText(FilledButton, 'Sign in').evaluate().isNotEmpty,
        what: 'the signed-out screen after the sign-out',
      );
      await elapse(tester);

      expect(state.discovery!.snapshot.status, DiscoveryStatus.idle);
      expect(state.discovery!.snapshot.identity, isNull);
      await foreground(tester);
      expect(net.refreshes(), hasLength(1), reason: 'nothing is sent unbound');

      net.holds[home] = Completer<void>();
      await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
      await settle(tester, done: () => shows('Alex'));
      expect(
        state.discovery!.snapshot.capability('search').lastKnown,
        CapabilityKind.unknown,
        reason: 'what the account last showed was forgotten at sign-out',
      );
      net.holds[home]!.complete();
      await elapse(tester);
    });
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
  group('server switches', () {
    late JsonWebKey key;
    late FakeBrowser browser;
    late _Net net;

    setUpAll(() => key = JsonWebKey.generate('RS256', keyBitLength: 2048));

    /// A saved server whose sign-in setup was never confirmed, with an account on it.
    Future<AppRootState> launchUnchecked(WidgetTester tester) async {
      await real(tester, () async {
        await phone.seed(servers: [uncheckedServer(home)], signIn: false);
        await phone.sessions().adopt(serverAt(home), signedIn());
      });
      await tester.pumpWidget(
        StubeApp(
          httpClient: net,
          browser: browser,
          openStorage: phone.open,
          secrets: phone.secrets,
          lockTimeout: const Duration(milliseconds: 200),
          now: () => clock,
        ),
      );
      await settle(tester);
      return tester.state<AppRootState>(find.byType(AppRoot));
    }

    Future<void> tap(WidgetTester tester, Finder finder, String until) async {
      await tester.tap(finder);
      await settle(tester, done: () => find.text(until).evaluate().isNotEmpty);
    }

    /// Asks again, accepts the move and arrives at the sign-in step of the new server.
    Future<void> followTheMove(WidgetTester tester) async {
      await tap(
        tester,
        find.widgetWithText(FilledButton, 'Try again'),
        'Use $_moved',
      );
      await tap(
        tester,
        find.text('Use $_shownMoved'),
        'Sign in to ${shownAddress(Uri.parse(_moved))}',
      );
    }

    Future<void> signIn(WidgetTester tester) async {
      await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
      await settle(
        tester,
        done: () =>
            find.bySemanticsLabel('Account, Alex').evaluate().isNotEmpty,
      );
      await elapse(tester);
    }

    final movedAlex = accountKeyFor(Uri.parse(_moved), subject);

    setUp(() {
      browser = FakeBrowser()..answer = FakeBrowser.approveFor(_moved);
      net = _Net(FakeServer(key, issuer: _moved)..browser = browser)
        ..claim = _moved;
    });

    testWidgets('confirmed_switch_binds_the_new_server_and_fetches_again', (
      tester,
    ) async {
      final state = await launchUnchecked(tester);
      expect(find.textContaining("Couldn't check"), findsOneWidget);
      await followTheMove(tester);
      await signIn(tester);

      final snapshot = state.discovery!.snapshot;
      expect(
        snapshot.identity,
        DiscoveryIdentity(origin: Uri.parse(_moved), accountKey: movedAlex),
      );
      expect(state.lastDiscoveryTrigger, DiscoveryTrigger.confirmedSwitch);
      expect(snapshot.status, DiscoveryStatus.succeeded);
      expect(net.refreshes(_moved), hasLength(1));
      expect(net.refreshes(home), isEmpty, reason: 'nothing asks the old one');
    });

    testWidgets(
      'confirmed_switch_unbinds_and_the_sign_in_on_the_new_server_binds_and_fetches',
      (tester) async {
        final state = await launchUnchecked(tester);
        var atBrowser = -1;
        browser.answer = (request) {
          atBrowser = net.discovery.length;
          return FakeBrowser.approveFor(_moved)(request);
        };
        await followTheMove(tester);
        final atSwitch = net.discovery.length;
        expect(net.refreshes(), isEmpty, reason: 'only the switch asked');
        expect(state.discovery!.snapshot.status, DiscoveryStatus.idle);
        expect(state.discovery!.snapshot.identity, isNull);

        await signIn(tester);

        expect(atBrowser, atSwitch, reason: 'the sign-in asks nothing');
        expect(
          net.discovery.length,
          atSwitch + 1,
          reason: 'the bind asks once',
        );
        expect(net.refreshes().single.url.origin, _moved);
        expect(state.discovery!.snapshot.generation, 1);
        expect(state.lastDiscoveryTrigger, DiscoveryTrigger.confirmedSwitch);
      },
    );

    testWidgets(
      'a_retry_of_a_refused_launch_that_calls_registry_add_rewrites_nothing_the_refresh_relies_on_and_confirms_nothing',
      (tester) async {
        net = _Net(FakeServer(key)..browser = browser);
        final state = await launchUnchecked(tester);
        expect(find.textContaining("Couldn't check"), findsOneWidget);
        expect(net.discovery, isEmpty, reason: 'a refused launch asks nothing');
        expect(state.discovery!.snapshot.status, DiscoveryStatus.idle);

        net.holds[home] = Completer<void>();
        await tester.tap(find.widgetWithText(FilledButton, 'Try again'));
        await settle(tester, done: () => net.refreshes().isNotEmpty);

        final added = net.discovery.where((r) => r.followRedirects);
        expect(added, hasLength(1), reason: 'the retry is registry.add alone');
        final pending = state.discovery!.snapshot;
        expect(pending.status, DiscoveryStatus.pending);
        expect(pending.confirmation, isNull, reason: 'add confirms nothing');
        final servers = File('${phone.root.path}/servers.json');
        final saved = servers.readAsStringSync();

        net.holds[home]!.complete();
        await elapse(tester);

        final done = state.discovery!.snapshot;
        expect(done.status, DiscoveryStatus.succeeded);
        expect(done.confirmation!.generation, done.generation);
        expect(
          servers.readAsStringSync(),
          saved,
          reason: 'the refresh rewrites no saved server',
        );
        expect(net.refreshes(), hasLength(1));
      },
    );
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

/// Restores the sessions it was given, so two accounts need no lock polling under the test clock.
class _Fixed extends AccountSessions {
  _Fixed(Directory base, SecretStore secrets, this.sessions)
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
      );

  final List<AccountSession> sessions;

  @override
  Future<RestoreResult> restore(List<Server> servers) async =>
      RestoreResult(sessions: sessions);

  @override
  Future<RestoreResult> restoreAccount(
    String accountKey,
    List<Server> servers,
  ) async => RestoreResult(
    sessions: [
      for (final s in sessions)
        if (s.record.accountKey == accountKey) s,
    ],
  );
}
