import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/app_root.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';

import 'app_fixture.dart';
import 'identity_fixture.dart';
import 'search_rig.dart';

const secondOrigin = 'https://second.example.org';
const bucketsPath = '/api/photos/v1/timeline/buckets';

String claimsFor(String account) => base64Url
    .encode(
      utf8.encode(
        jsonEncode({
          'sub': account,
          'sid': 'session-1',
          'hh': 'stube:identity:household:h1',
        }),
      ),
    )
    .replaceAll('=', '');

/// A server for two origins: discovery that lists `photos/asset`, a Library that answers or is
/// held or refused, a search, and the identity server of [FakeServer] for everything else.
class SearchNet extends http.BaseClient {
  SearchNet(this.identity);

  final FakeServer identity;
  final asked = <http.BaseRequest>[];
  final bucketHolds = <String, Completer<void>>{};
  final bucketStatus = <String, int>{};
  var refuseRefresh = false;
  Completer<void>? discoveryHold;

  /// Answers for the next discovery requests, in order, before the default one.
  final nextDiscovery = <Future<http.Response> Function()>[];
  int? discoveryStatus;
  var searchUnauthorized = false;
  var searchRateLimited = false;

  /// Answers a search request instead of the default page, when set.
  Future<http.Response> Function(http.Request request)? searchAnswer;

  /// The `search.source_types` discovery lists.
  List<Object?> sources = const ['photos/asset'];

  /// Answers the album search, the album lists and the household members, when set; a request
  /// for albums is otherwise answered with none.
  Future<http.Response> Function(http.Request request)? albumsAnswer;
  var bucketAsks = <String, int>{};

  /// Answers a `preview` request instead of the default picture, when set.
  Future<http.Response> Function(http.Request request)? previewAnswer;

  /// Whether a `thumb` request is answered with a small picture, not by the identity server.
  var healthyThumbnails = false;

  /// Answers a `thumb` request instead of the small picture, when set.
  Future<http.Response> Function(http.Request request)? thumbnailAnswer;

  /// Whether the household's Photos module reads as enabled, when set; otherwise the identity
  /// server answers the probe.
  bool? photosEnabled;

  /// Told of every request the moment it is dispatched, before anything else happens to it.
  void Function(http.BaseRequest request)? onDispatch;

  Iterable<http.BaseRequest> get searches =>
      asked.where((r) => r.url.path == '/api/v1/search');

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    onDispatch?.call(request);
    asked.add(request);
    final path = request.url.path;
    final origin = request.url.origin;
    if (path == '/.well-known/stube' && !request.followRedirects) {
      await discoveryHold?.future;
      if (nextDiscovery.isNotEmpty) {
        return _reply(await nextDiscovery.removeAt(0)());
      }
      final failing = discoveryStatus;
      if (failing != null) return _reply(http.Response('', failing));
      return _reply(
        searchJson({
          'name': 'Home',
          'version': '0.1.0',
          'modules': const <Object?>[],
          'links': {
            'openid-configuration': '$origin/.well-known/openid-configuration',
          },
          'search': {'source_types': sources},
        }),
      );
    }
    if (path == bucketsPath) {
      bucketAsks[origin] = (bucketAsks[origin] ?? 0) + 1;
      await bucketHolds[origin]?.future;
      final status = bucketStatus[origin] ?? 200;
      return _reply(
        status == 200
            ? searchJson({'buckets': const <Object?>[]})
            : searchProblem(status, 'forbidden'),
      );
    }
    final albums = albumsAnswer;
    if (albums != null &&
        request is http.Request &&
        (path == '/api/photos/v1/albums' ||
            path == '/api/v1/household/members' ||
            (path == '/api/v1/search' &&
                request.url.queryParameters['type'] == 'photos/album'))) {
      return _reply(await albums(request));
    }
    if (path == '/api/v1/search') {
      final custom = searchAnswer;
      if (custom != null && request is http.Request) {
        return _reply(await custom(request));
      }
      if (searchRateLimited) {
        return _reply(
          searchProblem(429, 'rate-limited', headers: {'retry-after': '600'}),
        );
      }
      return _reply(
        searchUnauthorized
            ? searchProblem(401, 'unauthenticated')
            : searchPage(0, 3),
      );
    }
    if (request is http.Request &&
        path == '/oauth/token' &&
        request.bodyFields['grant_type'] == 'refresh_token') {
      if (refuseRefresh) {
        return _reply(searchJson({'error': 'invalid_grant'}, 400));
      }
      final account = origin == secondOrigin
          ? 'stube:identity:account:bea'
          : subject;
      final token = 'e30.${claimsFor(account)}.sig.refresh${issued.length}';
      issued.add(token);
      return _reply(
        searchJson({
          'access_token': token,
          'refresh_token': refreshToken,
          'token_type': 'Bearer',
          'expires_in': 3600,
          'scope': 'openid offline_access core:read photos:read',
        }),
      );
    }
    if (request is http.Request && path.endsWith('/thumbnail/preview')) {
      return _reply(
        await (previewAnswer?.call(request) ??
            Future.value(
              http.Response.bytes(
                searchPng,
                200,
                headers: {'content-type': 'image/png'},
              ),
            )),
      );
    }
    if (photosEnabled != null && path == '/api/v1/household/modules') {
      return _reply(searchModules(photosEnabled: photosEnabled!));
    }
    if (request is http.Request &&
        thumbnailAnswer != null &&
        path.endsWith('/thumbnail/thumb')) {
      return _reply(await thumbnailAnswer!(request));
    }
    if (healthyThumbnails && path.endsWith('/thumbnail/thumb')) {
      return _reply(
        http.Response.bytes(
          searchPng,
          200,
          headers: {'content-type': 'image/png'},
        ),
      );
    }
    final response = await identity.client.send(request);
    if (request is http.Request &&
        path == '/oauth/token' &&
        request.bodyFields['grant_type'] == 'authorization_code') {
      // A sign-in's own token, told apart from every other one the app holds.
      final body = jsonDecode(await response.stream.bytesToString());
      final token = '${(body as Map)['access_token']}.signin${issued.length}';
      issued.add(token);
      return _reply(searchJson({...body, 'access_token': token}));
    }
    return response;
  }

  /// What the next discovery request answers: 'confirmed' (the default document), 'failed' (a 500)
  /// or 'unlisted' (a success that lists no source).
  void outcome(String name) {
    switch (name) {
      case 'failed':
        discoveryStatus = 500;
      case 'unlisted':
        nextDiscovery.add(
          () async => searchJson({
            'name': 'Home',
            'version': '0.1.0',
            'modules': const <Object?>[],
            'links': {
              'openid-configuration': '$home/.well-known/openid-configuration',
            },
            'search': {'source_types': <Object?>[]},
          }),
        );
    }
  }

  /// The access tokens this server handed out, in order.
  final issued = <String>[];

  Future<http.StreamedResponse> _reply(http.Response response) async =>
      http.StreamedResponse(
        Stream.value(response.bodyBytes),
        response.statusCode,
        headers: response.headers,
      );
}

class FixedSessions extends AccountSessions {
  FixedSessions(Directory base, SecretStore secrets, this.sessions)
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

/// The signed-in app over [SearchNet]: one or two accounts, the real Library read, the real
/// coordinator and registry, and the helpers every test of Search in the app needs.
class SignedInSearch {
  SignedInSearch._(this.phone, this.browser, this.net);

  final Phone phone;
  final FakeBrowser browser;
  final SearchNet net;

  /// The clock the app reads; a foreground return moves it on.
  var clock = DateTime.now().toUtc();

  /// Makes every saved server read as gone to the coordinator, as a stored server that changed
  /// would.
  var storedGone = false;

  static final JsonWebKey _key = JsonWebKey.generate(
    'RS256',
    keyBitLength: 2048,
  );

  static Future<SignedInSearch> create() async {
    final phone = await Phone.create();
    final browser = FakeBrowser();
    return SignedInSearch._(
      phone,
      browser,
      SearchNet(FakeServer(_key)..browser = browser),
    );
  }

  Future<void> dispose() => phone.dispose();

  Future<void> frames(WidgetTester tester) async {
    for (var i = 0; i < 8; i++) {
      await tester.pump(const Duration(milliseconds: 250));
    }
  }

  bool shows(String who) =>
      find.bySemanticsLabel('Account, $who').evaluate().isNotEmpty;

  AppRootState state(WidgetTester tester) =>
      tester.state<AppRootState>(find.byType(AppRoot, skipOffstage: false));

  /// The app's availability gate.
  PhotosSearchGate gate(WidgetTester tester) => state(tester).searchGate;

  Future<AppRootState> open(
    WidgetTester tester, {
    bool bea = false,
    List<NavigatorObserver> observers = const [],
    Size size = const Size(390, 844),
    double pixelRatio = 1,
    ThemeMode themeMode = ThemeMode.system,
    Widget Function(Widget app)? wrap,
  }) async {
    platform(TargetPlatform.android);
    tester.view.physicalSize = size * pixelRatio;
    tester.view.devicePixelRatio = pixelRatio;
    addTearDown(tester.view.reset);
    final fixed = <AccountSession>[];
    await real(tester, () async {
      fixed.add(
        (await phone.seed(servers: [serverAt(home), serverAt(secondOrigin)]))!,
      );
      if (bea) {
        final adopted = await phone.sessions().adopt(
          serverAt(secondOrigin),
          signedIn(account: 'stube:identity:account:bea', name: 'Bea'),
        );
        fixed.add((adopted as SessionAdopted).session);
      }
    });
    final app = StubeApp(
      httpClient: net,
      browser: browser,
      openStorage: phone.open,
      secrets: phone.secrets,
      lockTimeout: const Duration(milliseconds: 200),
      now: () => clock,
      navigatorObservers: observers,
      storedServerGone: (_) => storedGone,
      createSessions: bea
          ? (base) => FixedSessions(base, phone.secrets, fixed)
          : null,
      themeMode: themeMode,
    );
    await tester.pumpWidget(wrap == null ? app : wrap(app));
    await settle(tester, done: () => shows('Alex'));
    await settle(
      tester,
      done: () => find.byTooltip('Search').evaluate().isNotEmpty,
    );
    await elapse(tester);
    return state(tester);
  }

  Future<void> openSearch(WidgetTester tester) async {
    await tester.tap(find.byTooltip('Search'));
    await frames(tester);
    expect(find.byType(PhotosSearchScreen), findsOneWidget);
  }

  Future<void> search(WidgetTester tester, String text) async {
    await tester.enterText(find.byType(EditableText), text);
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await frames(tester);
  }

  Future<void> showAlbumsAndLibrary(WidgetTester tester) async {
    await tester.tap(find.text('Albums'));
    await frames(tester);
    await tester.tap(find.text('Library'));
    await frames(tester);
  }

  // The account sheet lives on the Library under the search route; something other than the
  // search screen (another window, a remote sign-out) can reach it, so the test calls it.
  Future<void> accountSheetUnderSearch(WidgetTester tester) async {
    final button = find.ancestor(
      of: find.byTooltip('Account', skipOffstage: false),
      matching: find.byType(IconButton, skipOffstage: false),
    );
    tester.widget<IconButton>(button.first).onPressed!();
    await frames(tester);
  }

  Future<void> signOut(WidgetTester tester) async {
    await accountSheetUnderSearch(tester);
    await tester.tap(find.widgetWithText(TextButton, 'Sign out'));
    await frames(tester);
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await settleOrFail(
      tester,
      done: () =>
          find.widgetWithText(FilledButton, 'Sign in').evaluate().isNotEmpty,
      what: 'the Sign in button after signing out',
    );
    await elapse(tester);
  }

  /// A return to the foreground, [after] later than the last one.
  Future<void> foreground(
    WidgetTester tester, {
    Duration after = const Duration(seconds: 5),
  }) async {
    clock = clock.add(after);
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
    await elapse(tester);
  }

  String fieldText(WidgetTester tester) =>
      tester.widget<EditableText>(find.byType(EditableText)).controller.text;

  /// Back from the open Search screen to the Library.
  Future<void> back(WidgetTester tester) async {
    await tester.tap(find.byType(BackButton));
    await frames(tester);
  }

  /// Whether the Library offers Search now.
  bool get offered => find.byTooltip('Search').evaluate().isNotEmpty;

  int get discoveryAsks =>
      net.asked.where((r) => r.url.path == '/.well-known/stube').length;

  DiscoverySnapshot snapshot(WidgetTester tester) =>
      state(tester).discoveryView!.snapshot;

  /// A foreground that is superseded by the next one learns of a Retry-After once it is too late
  /// to matter to its round, but the origin is held from then on: the next trigger is held while
  /// the snapshot stays the confirmed success of the foreground that superseded it.
  Future<void> holdOrigin(WidgetTester tester, {int seconds = 600}) async {
    final late = Completer<http.Response>();
    net.nextDiscovery.add(() => late.future);
    await foreground(tester);
    await foreground(tester);
    late.complete(
      searchProblem(429, 'rate-limited', headers: {'retry-after': '$seconds'}),
    );
    await elapse(tester);
    await frames(tester);
  }

  /// A search that is refused with a 401 whose refresh is refused too, until the screen asks the
  /// person to sign in again.
  Future<void> searchUntilSignInIsNeeded(
    WidgetTester tester,
    String text,
  ) async {
    net
      ..searchUnauthorized = true
      ..refuseRefresh = true;
    await search(tester, text);
    await settle(
      tester,
      done: () => find.text('Sign in again to search').evaluate().isNotEmpty,
    );
    expect(find.text('Sign in again to search'), findsOneWidget);
    net
      ..searchUnauthorized = false
      ..refuseRefresh = false;
  }

  /// The person signs in again from the screen's own action, as the same account, and the app
  /// binds the new session.
  ///
  /// [whileOpen] runs once the sign-in dialog is up, for something that happens meanwhile, such
  /// as a return to the foreground.
  Future<void> signInAgain(
    WidgetTester tester, {
    Future<void> Function()? whileOpen,
  }) async {
    browser.answer = FakeBrowser.approveOwn;
    await tester.tap(find.text('Sign in again'));
    await frames(tester);
    await whileOpen?.call();
    await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
    await settle(
      tester,
      done: () =>
          find.widgetWithText(FilledButton, 'Sign in').evaluate().isEmpty,
    );
    await elapse(tester);
    await frames(tester);
  }
}
