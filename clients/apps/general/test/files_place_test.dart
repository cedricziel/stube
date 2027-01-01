import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/files_place.dart';
import 'package:general/files_place_page.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import '../../../packages/stube_ui/test/support/large_text.dart';
import 'support/bundled_font.dart';
import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/german_screen.dart';
import 'support/home.dart';
import 'support/household_server.dart';

final _iphone = TargetPlatformVariant.only(TargetPlatform.iOS);
final _mac = TargetPlatformVariant.only(TargetPlatform.macOS);

/// The native side: it keeps one place and who it belongs to.
class _Phone {
  Map<String, Object?>? place;
  final calls = <MethodCall>[];
  Completer<void>? holdTurnOn;
  Completer<void>? holdState;
  bool refuses = false;
  bool ended = false;

  /// The folders with changes that the server does not have.
  List<String> kept = [];

  /// What the system keeps when the place goes.
  List<String> drafts = [];

  /// Whether it is turned on in the Mac's System Settings.
  bool allowed = true;

  Future<Object?> answer(MethodCall call) async {
    calls.add(call);
    switch (call.method) {
      case 'turnOn':
        await holdTurnOn?.future;
        if (refuses) throw PlatformException(code: 'failed', message: 'secret');
        place = (call.arguments as Map).cast<String, Object?>();
        ended = false;
        return _state;
      case 'turnOff':
        place = null;
        ended = false;
        kept = drafts;
        return _state;
      case 'forgetKept':
        kept = [];
      case 'state':
        await holdState?.future;
        return _state;
    }
    return null;
  }

  Map<String, Object?> get _state => {
    'status': place == null
        ? 'off'
        : ended
        ? 'ended'
        : allowed
        ? 'on'
        : 'disabled',
    'household': place?['household'],
    'account': place?['account'],
    'kept': kept,
  };

  List<String> get changes => [
    for (final call in calls)
      if (call.method != 'state' && call.method != 'check') call.method,
  ];

  int get checks => calls.where((c) => c.method == 'check').length;
}

/// Like a real server, and unlike [HouseholdServer], the app list wants a token and a refresh
/// gives one.
class _WantsToken extends http.BaseClient {
  _WantsToken(this.inner);

  final http.Client inner;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    if (request is http.Request &&
        request.url.path == '/oauth/token' &&
        request.bodyFields['grant_type'] == 'refresh_token') {
      final token = jsonEncode({
        'access_token': accessFor(homeId),
        'refresh_token': 'renewed',
        'expires_in': 900,
      });
      return http.StreamedResponse(
        Stream.value(utf8.encode(token)),
        200,
        headers: {'content-type': 'application/json'},
      );
    }
    if (request.url.path == '/api/v1/household/modules' &&
        !request.headers.containsKey('authorization')) {
      final problem = jsonEncode({
        'type': 'urn:stube:problem:unauthenticated',
        'title': 'Unauthenticated',
        'status': 401,
      });
      return http.StreamedResponse(
        Stream.value(utf8.encode(problem)),
        401,
        headers: {'content-type': 'application/problem+json'},
      );
    }
    return inner.send(request);
  }
}

/// A server that stops answering.
class _CanVanish extends http.BaseClient {
  _CanVanish(this.inner);

  static bool gone = false;
  final http.Client inner;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) =>
      gone ? throw http.ClientException('no connection') : inner.send(request);
}

/// The setting that shows Stube in the Files app or Finder, from the settings row through the real shell
/// with a synthetic server and native side.
void main() {
  late Phone phone;
  late HouseholdServer server;
  late AccountSession session;
  late AccountSessions sessions;
  late _Phone native;

  setUpAll(loadBundledFont);

  setUp(() async {
    phone = await Phone.create();
    server = HouseholdServer();
    final signedIn = await signInTo(phone, server.client);
    session = signedIn.session;
    sessions = signedIn.sessions;
    native = _Phone();
  });

  tearDown(() => phone.dispose());

  Map<String, Object?> placeOf(String household) => {
    'household': household,
    'account': session.record.accountKey,
  };

  Future<void> openSettings(
    WidgetTester tester, {
    StubeLanguage language = StubeLanguage.english,
    bool bridged = true,
    http.Client? client,
  }) async {
    if (bridged) {
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        filesPlaceChannel,
        native.answer,
      );
      addTearDown(
        () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          filesPlaceChannel,
          null,
        ),
      );
    }
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (context, child) =>
            StubeLanguageScope(language: language, child: child!),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: client ?? server.client,
          webSession: WebSessionCleanup(FakeCookieStore()),
          onSignInAgain: () {},
          onSignedOut: (_, _) {},
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () => find.byType(StubeScaffold).evaluate().isNotEmpty,
      what: 'the signed-in shell',
    );
    await chooseSettings(tester);
    await tester.pumpAndSettle();
  }

  Future<void> tap(WidgetTester tester, String label) async {
    await tester.ensureVisible(find.text(label));
    await tester.pumpAndSettle();
    await tester.tap(find.text(label));
    await tester.pumpAndSettle();
  }

  testWidgets('shows_the_place_with_a_code_and_no_token', (tester) async {
    await openSettings(tester);
    expect(find.text('Off'), findsOneWidget);
    await tap(tester, 'Show in Files');
    expect(find.textContaining('mail'), findsOneWidget);
    await tap(tester, 'Turn on');

    expect(find.textContaining('Stube is in the Files app'), findsOneWidget);
    expect(server.filesPlaceCodes, [homeId]);
    final sent = native.calls.singleWhere((c) => c.method == 'turnOn');
    expect(sent.arguments, {
      'code': 'place-code-1',
      'server': home,
      'name': 'Flat',
      ...placeOf(homeId),
    });

    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.text('On'), findsOneWidget);
  }, variant: _iphone);

  // A restart knows the household only once the app list renewed the token.
  testWidgets('a_cold_start_reads_the_place_without_a_return_to_hub', (
    tester,
  ) async {
    final client = _WantsToken(server.client);
    session = (await real(tester, () async {
      final restored = await AccountSessions(
        base: phone.accounts,
        secrets: phone.secrets,
        hooks: const AccountSignOutHooks.none(),
        httpClient: client,
      ).restore([serverAt(home)]);
      return restored.sessions.single;
    }))!;
    expect(session.tokens.household, isNull);
    native.place = {
      'household': homeId,
      'account': accountKeyFor(Uri.parse('https://cabin.example.org'), subject),
    };
    await openSettings(tester, client: client);
    await settleOrFail(
      tester,
      done: () => native.changes.isNotEmpty,
      what: 'the other place to go',
    );
    await tester.pumpAndSettle();

    expect(native.changes, ['turnOff']);
    expect(find.text('Off'), findsOneWidget);
  }, variant: _iphone);

  testWidgets('looks_for_changes_while_hub_is_open', (tester) async {
    native.place = placeOf(homeId);
    await openSettings(tester);
    final opened = native.checks;
    expect(opened, greaterThan(0));
    await tester.pump(const Duration(minutes: 1));
    expect(native.checks, opened + 1);

    void become(AppLifecycleState state) =>
        tester.binding.handleAppLifecycleStateChanged(state);
    become(AppLifecycleState.inactive);
    become(AppLifecycleState.hidden);
    await tester.pump(const Duration(minutes: 1));
    expect(native.checks, opened + 2, reason: 'a hidden Mac window still runs');
    become(AppLifecycleState.paused);
    await tester.pump(const Duration(minutes: 3));
    expect(native.checks, opened + 2);
    become(AppLifecycleState.hidden);
    become(AppLifecycleState.inactive);
    become(AppLifecycleState.resumed);
    await tester.pumpAndSettle();
    expect(native.checks, opened + 3);

    await tap(tester, 'Show in Files');
    await tap(tester, 'Turn off');
    await tester.pump(const Duration(minutes: 3));
    expect(native.checks, opened + 3);
  }, variant: _iphone);

  testWidgets('a_place_just_turned_on_looks_for_changes', (tester) async {
    await openSettings(tester);
    await tester.pump(const Duration(minutes: 2));
    expect(native.checks, 0);
    await tap(tester, 'Show in Files');
    await tap(tester, 'Turn on');
    await tester.pump(const Duration(minutes: 1));
    expect(native.checks, greaterThan(0));
  }, variant: _iphone);

  testWidgets('turns_it_off', (tester) async {
    native.place = placeOf(homeId);
    await openSettings(tester);
    await tap(tester, 'Show in Files');
    await tap(tester, 'Turn off');
    expect(native.changes, ['turnOff']);
    expect(find.text('Turn on'), findsOneWidget);
  }, variant: _iphone);

  testWidgets('says_while_it_connects_and_asks_once', (tester) async {
    server.holdFilesPlace = Completer();
    await openSettings(tester);
    await tap(tester, 'Show in Files');
    await tester.tap(find.text('Turn on'));
    await tester.pump();
    expect(find.text('Connecting'), findsOneWidget);
    expect(
      tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
      isNull,
    );
    server.holdFilesPlace!.complete();
    await tester.pumpAndSettle();
    expect(server.filesPlaceCodes, hasLength(1));
    expect(find.text('Turn off'), findsOneWidget);
  }, variant: _iphone);

  testWidgets('an_older_server_needs_an_update', (tester) async {
    server.filesPlaceStatus = 404;
    await openSettings(tester);
    await tap(tester, 'Show in Files');
    await tap(tester, 'Turn on');
    expect(find.textContaining('server needs an update'), findsOneWidget);
    expect(native.changes, isEmpty);
  }, variant: _iphone);

  testWidgets('a_refusal_of_the_phone_can_be_tried_again', (tester) async {
    native.refuses = true;
    await openSettings(tester);
    await tap(tester, 'Show in Files');
    await tap(tester, 'Turn on');
    expect(find.textContaining('Could not change this'), findsOneWidget);
    expect(find.textContaining('secret'), findsNothing);
    native.refuses = false;
    await tap(tester, 'Turn on');
    expect(find.textContaining('Stube is in the Files app'), findsOneWidget);
    expect(server.filesPlaceCodes, hasLength(2));
  }, variant: _iphone);

  testWidgets('a_system_that_never_answers_does_not_hold_the_page', (
    tester,
  ) async {
    native.holdTurnOn = Completer();
    await openSettings(tester);
    await tap(tester, 'Show in Files');
    await tester.tap(find.text('Turn on'));
    await settle(tester, done: () => native.changes.isNotEmpty);
    await tester.pump(const Duration(minutes: 1));
    await tester.pumpAndSettle();
    expect(find.textContaining('Could not change this'), findsOneWidget);
    expect(
      tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
      isNotNull,
    );
  }, variant: _iphone);

  testWidgets('a_reading_that_is_never_answered_ends_with_the_screen', (
    tester,
  ) async {
    native.holdState = Completer();
    await openSettings(tester);
    expect(find.text('Files app'), findsNothing);
    // The test framework refuses a timer that is still running after this.
    await tester.pumpWidget(const SizedBox.shrink());
  }, variant: _iphone);

  testWidgets('an_ended_sign_in_can_be_renewed', (tester) async {
    native
      ..place = placeOf(homeId)
      ..ended = true;
    await openSettings(tester);
    expect(find.text('Signed out'), findsOneWidget);
    await tap(tester, 'Show in Files');
    expect(find.textContaining('sign-in for the Files app'), findsOneWidget);
    await tap(tester, 'Sign in again');
    expect(find.textContaining('Stube is in the Files app'), findsOneWidget);
  }, variant: _iphone);

  testWidgets('switching_the_household_ends_it', (tester) async {
    native.place = placeOf(homeId);
    server.modules[cabinId] = [navModule('files', 'Files', icon: 'folder')];
    await openSettings(tester);
    await tap(tester, 'Household');
    await tester.tap(find.text('Cabin'));
    await settleOrFail(
      tester,
      done: () => find.text('Switched to Cabin').evaluate().isNotEmpty,
      what: 'the other household',
    );
    expect(native.changes, ['turnOff']);
    await chooseSettings(tester);
    await tester.pumpAndSettle();
    expect(find.text('Off'), findsOneWidget);
  }, variant: _iphone);

  testWidgets('a_place_of_another_account_goes', (tester) async {
    native.place = {'household': homeId, 'account': 'somebody'};
    await openSettings(tester);
    expect(native.changes, ['turnOff']);
    expect(find.text('Off'), findsOneWidget);
  }, variant: _iphone);

  testWidgets('a_place_added_while_hub_leaves_goes_again', (tester) async {
    native.holdTurnOn = Completer();
    await openSettings(tester);
    await tap(tester, 'Show in Files');
    await tester.tap(find.text('Turn on'));
    await settle(tester, done: () => native.changes.isNotEmpty);
    await tester.pumpWidget(const SizedBox());
    native.holdTurnOn!.complete();
    await settle(tester, done: () => native.changes.length > 1);
    expect(native.changes, ['turnOn', 'turnOff']);
    expect(native.place, isNull);
  }, variant: _iphone);

  testWidgets('a_code_that_comes_too_late_is_not_used', (tester) async {
    server.holdFilesPlace = Completer();
    await openSettings(tester);
    await tap(tester, 'Show in Files');
    await tester.tap(find.text('Turn on'));
    await tester.pump();
    await tester.pumpWidget(const SizedBox());
    server.holdFilesPlace!.complete();
    await settle(tester, done: () => server.filesPlaceCodes.isNotEmpty);
    expect(native.changes, isEmpty);
  }, variant: _iphone);

  testWidgets('stays_hidden_without_a_native_side', (tester) async {
    await openSettings(tester, bridged: false);
    expect(find.text('Show in Files'), findsNothing);
  }, variant: _iphone);

  testWidgets('a_build_without_the_extension_hides_a_place_that_was_on', (
    tester,
  ) async {
    await openSettings(tester);
    await tap(tester, 'Show in Files');
    await tap(tester, 'Turn on');
    await tester.pumpWidget(const SizedBox());
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      filesPlaceChannel,
      null,
    );

    await openSettings(tester, bridged: false);
    expect(find.text('Show in Files'), findsNothing);
    expect(tester.takeException(), isNull);
  }, variant: _iphone);

  testWidgets('stays_hidden_in_a_household_without_files', (tester) async {
    server.modules[homeId] = [navModule('music', 'Music', icon: 'music')];
    await openSettings(tester);
    expect(find.text('Show in Files'), findsNothing);
  }, variant: _iphone);

  testWidgets('shows_the_place_in_finder', (tester) async {
    await openSettings(tester);
    expect(find.text('Show in Files'), findsNothing);
    await tap(tester, 'Show in Finder');
    await tap(tester, 'Turn on');
    expect(find.textContaining('Stube is in Finder'), findsOneWidget);
    expect(native.place, containsPair('household', homeId));
  }, variant: _mac);

  testWidgets('showsTheWayToSystemSettings', (tester) async {
    native.allowed = false;
    await openSettings(tester);
    await tap(tester, 'Show in Finder');
    await tap(tester, 'Turn on');
    expect(find.textContaining('System Settings'), findsOneWidget);
    expect(find.text('Turn on'), findsNothing);

    native.allowed = true;
    tester.binding
      ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
      ..handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pumpAndSettle();
    expect(find.textContaining('Stube is in Finder'), findsOneWidget);
  }, variant: _mac);

  testWidgets('a_place_turned_off_by_the_mac_goes_with_its_account', (
    tester,
  ) async {
    native
      ..allowed = false
      ..place = {'household': homeId, 'account': 'somebody'};
    await openSettings(tester);
    expect(native.changes, ['turnOff']);
    expect(find.text('Off'), findsOneWidget);
  }, variant: _mac);

  testWidgets('names_the_folder_of_unsent_changes', (tester) async {
    native
      ..place = placeOf(homeId)
      ..drafts = ['Stube Hub (kept)'];
    await openSettings(tester);
    await tap(tester, 'Show in Finder');
    await tap(tester, 'Turn off');
    expect(find.textContaining('“Stube Hub (kept)”'), findsOneWidget);
    await tap(tester, 'Show folder');
    expect(native.changes, ['turnOff', 'showKept']);

    await tap(tester, 'Done');
    expect(native.changes.last, 'forgetKept');
    expect(find.textContaining('Stube Hub (kept)'), findsNothing);
  }, variant: _mac);

  // Signing out or an ended sign-in removes the place while nobody looks at the page.
  testWidgets('the_settings_point_to_unsent_changes', (tester) async {
    native.kept = ['Stube Hub (kept)'];
    server.modules[homeId] = [navModule('music', 'Music', icon: 'music')];
    await openSettings(tester);
    expect(find.text('Check your changes'), findsOneWidget);
    await tap(tester, 'Show in Finder');
    expect(find.textContaining('“Stube Hub (kept)”'), findsOneWidget);
  }, variant: _mac);

  testWidgets('turnsOffWithoutAServer', (tester) async {
    native.place = placeOf(homeId);
    await openSettings(tester, client: _CanVanish(server.client));
    await tap(tester, 'Show in Finder');
    _CanVanish.gone = true;
    addTearDown(() => _CanVanish.gone = false);
    await tap(tester, 'Turn off');
    expect(native.changes, ['turnOff']);
    expect(find.text('Turn on'), findsOneWidget);
  }, variant: _mac);

  for (final language in StubeLanguage.values) {
    testWidgets(
      'reads_well_large_in_${language.name}',
      (tester) async {
        useLargeTextPhone(tester);
        final mac = defaultTargetPlatform == TargetPlatform.macOS;
        // A narrow window; only a Mac can turn it off, and its word for the settings is long.
        if (mac) tester.view.physicalSize = const Size(480, 640);
        native.place = placeOf(homeId);
        tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          filesPlaceChannel,
          native.answer,
        );
        final place = FilesPlace(
          household: homeId,
          account: session.record.accountKey,
          server: session.server.origin,
          api: () => throw StateError('no request is due'),
          isCurrent: () => true,
        );
        addTearDown(place.dispose);
        await place.read();
        await tester.pumpWidget(
          MaterialApp(
            theme: StubeTheme.light(),
            home: StubeLanguageScope(
              language: language,
              child: FilesPlacePage(place: place),
            ),
          ),
        );
        for (final status in ['on', if (mac) 'disabled', 'off', 'ended']) {
          native.allowed = status != 'disabled';
          if (status == 'off') native.place = null;
          native.kept = [if (mac && status == 'off') 'Stube Hub'];
          native.ended = status == 'ended';
          if (native.ended) native.place = placeOf(homeId);
          await place.read();
          await tester.pumpAndSettle();
          expectReadable(tester);
          if (language.locale.languageCode == 'de') {
            expectGerman(
              tester,
              formal: language == StubeLanguage.germanFormal,
            );
          }
        }
      },
      variant: const TargetPlatformVariant({
        TargetPlatform.iOS,
        TargetPlatform.macOS,
      }),
    );
  }
}
