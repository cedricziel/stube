import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/native_module_mount.dart';
import 'package:general/modules_index.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart' hide ModuleInfo;
import 'package:stube_module/stube_module.dart' as host;

import 'support/fixture.dart';
import 'support/household_server.dart';
import 'support/native_server.dart';

/// A module that shows its context's session and records what it was given.
class _Module implements host.NativeModule {
  _Module(this.contract, this.built);

  @override
  final String contract;
  final List<host.NativeModuleContext> built;

  @override
  String get id => 'photos';

  @override
  Widget build(BuildContext context, host.NativeModuleContext ctx) {
    built.add(ctx);
    return Text('photos for ${ctx.session.householdId}');
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late Phone phone;
  late HouseholdServer households;
  late NativeServer server;
  late AccountSession session;
  late List<host.NativeModuleContext> built;
  late List<String> toasts;
  late List<AccountSession> ended;
  var signInAgain = 0;

  setUp(() async {
    phone = await Phone.create();
    households = HouseholdServer();
    server = NativeServer(households);
    session = (await signInTo(phone, server)).session;
    built = [];
    toasts = [];
    ended = [];
    signInAgain = 0;
  });
  tearDown(() => phone.dispose());

  NativeModuleFactory fake({String contract = '^1'}) =>
      ({
        required session,
        required httpClient,
        onSignInAgain,
        openSourceFile,
      }) => _Module(contract, built);

  NativeModuleMount mount({List<NativeModuleFactory>? factories}) =>
      NativeModuleMount(
        moduleId: 'photos',
        session: session,
        httpClient: server,
        factories: factories ?? [fake()],
        onToast: (message, kind) => toasts.add(message),
        onAuthenticationFailure: (s) async => ended.add(s),
        onSignInAgain: () => signInAgain++,
      );

  Future<NativeModuleMount> started({
    List<NativeModuleFactory>? factories,
  }) async {
    final m = mount(factories: factories);
    await m.start();
    return m;
  }

  Future<void> pause() =>
      Future<void>.delayed(const Duration(milliseconds: 30));

  Future<void> expectNothingBuilt(NativeModuleMount m) async {
    expect(m.mode, ModuleHostMode.browser);
    expect(built, isEmpty);
    expect(server.libraryReads(), 0);
  }

  test('mount_builds_the_module_for_the_verified_session', () async {
    final m = await started();

    expect(m.phase, NativeMountPhase.ready);
    expect(m.mode, ModuleHostMode.native);
    expect(server.count('/api/v1/ui/manifest'), 1);
    expect(server.count('/api/v1/me/session'), 1);
    expect(server.requests.map((r) => r.household).toSet(), {homeId});
  });

  testWidgets('the_context_carries_the_session_the_server_reported', (
    tester,
  ) async {
    server.sessionRole = 'admin';
    final m = mount()..updateLocale('de-AT');
    await tester.runAsync(m.start);
    late BuildContext context;
    await tester.pumpWidget(
      Builder(
        builder: (c) {
          context = c;
          return const SizedBox();
        },
      ),
    );

    expect(m.buildPage(context), isA<Text>());
    final ctx = built.single;
    expect(ctx.module.id, 'photos');
    expect(ctx.module.version, '0.1.0');
    expect(ctx.basePath, '/app/photos');
    expect(ctx.contractVersion, host.webContractVersion);
    expect(ctx.session.accountId, subject);
    expect(ctx.session.householdId, homeId);
    expect(ctx.session.role, 'admin');
    expect(ctx.session.displayName, 'Alex');
    expect(ctx.session.locale, 'de-AT');
    expect(ctx.session.scopes, ['core:read', 'photos:read']);
    ctx.toast('hello');
    expect(toasts, ['hello']);
  });

  test('a_denied_manifest_builds_nothing_and_reads_no_session', () async {
    server.photosAuthorized[homeId] = false;

    final m = await started();

    expect(m.phase, NativeMountPhase.denied);
    expect(server.count('/api/v1/me/session'), 0);
    await expectNothingBuilt(m);
  });

  test('a_manifest_the_token_may_not_read_is_denied', () async {
    server.manifestStatus = 403;

    expect((await started()).phase, NativeMountPhase.denied);
    expect(built, isEmpty);
  });

  test('a_session_the_token_may_not_read_is_denied', () async {
    server.sessionStatus = 403;

    final m = await started();

    expect(m.phase, NativeMountPhase.denied);
    await expectNothingBuilt(m);
  });

  test('a_manifest_of_another_household_builds_nothing', () async {
    server.manifestHousehold = cabinId;

    final m = await started();

    expect(m.phase, NativeMountPhase.mismatch);
    expect(server.count('/api/v1/me/session'), 0);
    await expectNothingBuilt(m);
  });

  test('a_session_of_another_household_builds_nothing', () async {
    server.sessionHousehold = cabinId;

    final m = await started();

    expect(m.phase, NativeMountPhase.mismatch);
    await expectNothingBuilt(m);
  });

  test('a_session_of_another_account_builds_nothing', () async {
    server.sessionAccount = 'stube:identity:account:bea';

    final m = await started();

    expect(m.phase, NativeMountPhase.mismatch);
    await expectNothingBuilt(m);
  });

  test('no_native_package_is_the_browser_landing', () async {
    final m = await started(factories: const []);

    expect(m.phase, NativeMountPhase.browser);
    expect(m.offered, isTrue);
    expect(server.count('/api/v1/me/session'), 0);
    await expectNothingBuilt(m);
  });

  test('a_package_that_needs_a_newer_server_is_the_browser_landing', () async {
    final m = await started(factories: [fake(contract: '^2')]);

    expect(m.phase, NativeMountPhase.browser);
    await expectNothingBuilt(m);
  });

  test('a_manifest_without_photos_is_the_browser_landing', () async {
    server.photosEnabled[homeId] = false;

    final m = await started();

    expect(m.phase, NativeMountPhase.browser);
    expect(m.offered, isFalse);
    await expectNothingBuilt(m);
  });

  test('a_sign_in_the_server_ended_asks_to_sign_in_again', () async {
    server.revoked = true;

    final m = await started();

    expect(m.phase, NativeMountPhase.signInAgain);
    await expectNothingBuilt(m);
  });

  test('a_failed_read_offers_try_again_and_try_again_reads_anew', () async {
    server.manifestStatus = 503;
    final m = await started();
    expect(m.phase, NativeMountPhase.unavailable);
    expect(built, isEmpty);

    server.manifestStatus = null;
    await m.restart();

    expect(m.phase, NativeMountPhase.ready);
    expect(server.count('/api/v1/ui/manifest'), 2);
  });

  test('a_mount_retired_during_the_manifest_read_builds_nothing', () async {
    final gate = server.holdNextManifest = Completer<void>();
    final m = mount();
    final run = m.start();
    await pause();

    m.retire();
    gate.complete();
    await run;

    expect(m.phase, NativeMountPhase.preparing);
    expect(server.count('/api/v1/me/session'), 0);
    await expectNothingBuilt(m);
  });

  test('a_mount_retired_during_the_session_read_builds_nothing', () async {
    final gate = server.holdNextSession = Completer<void>();
    final m = mount();
    final run = m.start();
    await pause();

    m.retire();
    gate.complete();
    await run;

    await expectNothingBuilt(m);
  });

  test('a_household_switch_during_the_read_drops_the_answer', () async {
    final gate = server.holdNextSession = Completer<void>();
    final m = mount();
    final run = m.start();
    await pause();

    await session.tokens.switchHousehold(cabinId);
    gate.complete();
    await run;

    expect(m.phase, isNot(NativeMountPhase.ready));
    await expectNothingBuilt(m);
  });

  testWidgets('retiring_completes_disposed_and_shows_nothing_more', (
    tester,
  ) async {
    final m = await tester.runAsync(started) as NativeModuleMount;
    late BuildContext context;
    await tester.pumpWidget(
      Builder(
        builder: (c) {
          context = c;
          return const SizedBox();
        },
      ),
    );
    m.buildPage(context);
    var disposed = false;
    unawaited(built.single.disposed.then((_) => disposed = true));

    m.retire();
    await tester.runAsync(pause);
    await tester.pump();

    expect(disposed, isTrue);
    expect(m.buildPage(context), isNull);
    built.single.toast('late');
    expect(toasts, isEmpty);
  });

  testWidgets('a_module_reports_its_page_without_an_echo', (tester) async {
    final m = await tester.runAsync(started) as NativeModuleMount;
    late BuildContext context;
    await tester.pumpWidget(
      Builder(
        builder: (c) {
          context = c;
          return const SizedBox();
        },
      ),
    );
    m.buildPage(context);
    final ctx = built.single;
    final asked = <String>[];
    final routes = ctx.routeChanges.listen((route) => asked.add(route.path));
    var changes = 0;
    m.addListener(() => changes++);

    ctx
      ..navigate('/asset/1')
      ..navigate('/asset/1');
    expect(m.route, '/asset/1');
    expect(changes, 1);
    m.openRoute('/asset/2');
    await tester.pump();
    expect(m.route, '/asset/2');
    expect(asked, ['/asset/2'], reason: 'only what Hub asked for');

    m.retire();
    ctx.navigate('/asset/3');
    expect(m.route, '/');
    unawaited(routes.cancel());
  });

  testWidgets('members_the_app_cannot_honor_refuse', (tester) async {
    final m = await tester.runAsync(started) as NativeModuleMount;
    late BuildContext context;
    await tester.pumpWidget(
      Builder(
        builder: (c) {
          context = c;
          return const SizedBox();
        },
      ),
    );
    m.buildPage(context);
    final ctx = built.single;

    expect(ctx.dnd.pointerDrag, isFalse);
    expect(() => ctx.dnd.offer(const []), throwsUnsupportedError);
    await expectLater(ctx.background.start('sync'), throwsUnsupportedError);
    expect(ctx.background.running('sync'), isFalse);
    await expectLater(ctx.openModule('files'), throwsUnsupportedError);
    await expectLater(
      ctx.objects.open(const host.ObjectRef.unresolved('x')),
      throwsUnsupportedError,
    );
    expect(await ctx.events.subscribe(['photos/asset']).isEmpty, isTrue);
    expect(ctx.intent, isNull);
    m.retire();
  });
}
