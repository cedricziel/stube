// Stube stays in the iPhone's Files app while Hub holds the account it was added for.

import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/files_place.dart' show filesPlaceChannel;
import 'package:general/general_storage.dart';
import 'package:general/main.dart';
import 'package:http/http.dart' as http;
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/home.dart';

const _household = 'stube:identity:household:h1';
const _cabin = 'https://cabin.example.org';

/// The server of [FakeServer], until told to refuse the app list, to end the sign-in or to
/// sign somebody else in.
class _Server extends http.BaseClient {
  _Server(this.key, this.fake, this.browser);

  final JsonWebKey key;
  final FakeServer fake;
  final FakeBrowser browser;
  late final http.Client _inner = fake.client;

  var refuses = false;
  var ended = false;

  /// Runs before each refusal.
  void Function()? onRefused;

  /// Who the next sign-in is for.
  var account = subject;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final path = request.url.path;
    if (path == '/oauth/token' && request is http.Request) {
      final grant = request.bodyFields['grant_type'];
      if (grant == 'refresh_token' && ended) {
        return _json(400, {'error': 'invalid_grant'});
      }
      if (grant == 'authorization_code') {
        final answer = await _inner.send(request);
        final tokens = jsonDecode(
          await answer.stream.bytesToString(),
        ) as Map<String, Object?>;
        return _json(200, {
          ...tokens,
          'id_token': signedIdToken(
            key,
            nonce: browser.opened.last.queryParameters['nonce'],
            account: account,
            issuer: request.url.origin,
          ),
        });
      }
    }
    // Like a real server, the app list wants a token: a restored sign-in renews it at once.
    // A refused token is refused by the whole core: another core read that got through would
    // count the core as accepted again and take the banner away.
    final appList = path == '/api/v1/household/modules';
    if (refuses && path.startsWith('/api/v1/') ||
        appList && !request.headers.containsKey('authorization')) {
      if (refuses && appList) onRefused?.call();
      return _json(401, {
        'type': 'urn:stube:problem:unauthenticated',
        'title': 'Unauthenticated',
        'status': 401,
      }, 'application/problem+json');
    }
    return _inner.send(request);
  }

  static http.StreamedResponse _json(
    int status,
    Object body, [
    String type = 'application/json',
  ]) => http.StreamedResponse(
    Stream.value(utf8.encode(jsonEncode(body))),
    status,
    headers: {'content-type': type},
  );
}

void main() {
  late Phone phone;
  late FakeBrowser browser;
  late _Server server;

  /// What the Files app holds: the account and household of the entry, or nothing.
  Map<String, Object?>? entry;

  setUp(() async {
    phone = await Phone.create();
    browser = FakeBrowser();
    final key = JsonWebKey.generate('RS256', keyBitLength: 2048);
    final fake = FakeServer(key)..modules = [module('files')];
    server = _Server(key, fake, browser);
  });

  tearDown(() => phone.dispose());

  Future<void> until(WidgetTester tester, bool Function() done, String what) =>
      settleOrFail(tester, done: done, what: what);

  bool shows(Finder finder) => finder.evaluate().isNotEmpty;

  /// Starts Hub signed in, with Stube in the Files app.
  Future<void> start(WidgetTester tester, {String? added}) async {
    platform(TargetPlatform.iOS);
    tester.view
      ..physicalSize = const Size(390, 844)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(
      generalStorageChannel,
      (_) async => true,
    );
    messenger.setMockMethodCallHandler(filesPlaceChannel, (call) async {
      if (call.method == 'turnOff') entry = null;
      if (call.method != 'state') return null;
      return {'status': entry == null ? 'off' : 'on', ...?entry};
    });
    addTearDown(() {
      messenger.setMockMethodCallHandler(generalStorageChannel, null);
      messenger.setMockMethodCallHandler(filesPlaceChannel, null);
    });
    final session = (await real(tester, phone.seed))!;
    entry = {
      'household': _household,
      'account': added ?? session.record.accountKey,
    };
    await tester.pumpWidget(
      StubeApp(
        httpClient: server,
        openStorage: phone.open,
        secrets: phone.secrets,
        browser: browser,
        webviewCookies: FakeCookieStore(),
        debugServers: false,
        themeMode: ThemeMode.light,
      ),
    );
    await until(
      tester,
      () => shows(find.byType(NavigationBar)),
      'the signed-in shell',
    );
    await tester.pumpAndSettle();
  }

  Future<void> backgroundAndBack(WidgetTester tester) async {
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
  }

  final signInButton = find.widgetWithText(FilledButton, 'Sign in');

  /// Has the server refuse the app list and takes the banner's way to the sign-in page.
  Future<void> signInAgain(WidgetTester tester) async {
    server.refuses = true;
    await backgroundAndBack(tester);
    final again = find.widgetWithText(TextButton, 'Sign in again');
    await until(tester, () => shows(again), 'the offer to sign in again');
    await tester.tap(again);
    await until(tester, () => shows(signInButton), 'the sign-in page');
    server.refuses = false;
  }

  Future<void> signIn(WidgetTester tester) async {
    await tester.tap(signInButton);
    await until(
      tester,
      () => shows(find.byType(NavigationBar)),
      'the signed-in shell',
    );
    // The new shell asks the device what the Files app holds.
    await tester.pumpAndSettle();
  }

  testWidgets('signing in again keeps the entry, cancelled or done', (
    tester,
  ) async {
    await start(tester);
    await signInAgain(tester);
    expect(entry, isNotNull);

    browser.answer = FakeBrowser.close;
    await tester.tap(signInButton);
    await tester.pumpAndSettle();
    expect(browser.opened, hasLength(1));
    expect(entry, isNotNull);

    browser.answer = FakeBrowser.approve;
    await signIn(tester);
    expect(entry, isNotNull);
  });

  testWidgets('signing out removes the entry', (tester) async {
    await start(tester);
    await chooseSettings(tester);
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Sign out'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Sign out'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await until(tester, () => shows(signInButton), 'the sign-in page');
    expect(entry, isNull);
  });

  testWidgets('an ended sign-in removes the entry', (tester) async {
    await start(tester);
    server
      ..refuses = true
      ..ended = true;
    await backgroundAndBack(tester);
    await until(tester, () => shows(signInButton), 'the sign-in page');
    expect(entry, isNull);
  });

  testWidgets('a lost token removes the entry', (tester) async {
    await start(tester);
    var refusals = 0;
    server
      ..refuses = true
      // The refusal after the refresh.
      ..onRefused = () {
        if (++refusals > 1) phone.secrets.values.clear();
      };
    await backgroundAndBack(tester);
    await until(tester, () => shows(signInButton), 'the sign-in page');
    expect(entry, isNull);
  });

  testWidgets('signing in as another person removes the entry', (tester) async {
    await start(tester);
    await signInAgain(tester);
    server.account = 'stube:identity:account:sam';
    await signIn(tester);
    await until(tester, () => entry == null, 'the entry to go');
  });

  testWidgets('asking for another address keeps the entry', (tester) async {
    await start(tester);
    await signInAgain(tester);
    await tester.tap(find.text('Use a different address'));
    await tester.pumpAndSettle();
    expect(find.text('Find your Stube'), findsOneWidget);
    expect(entry, isNotNull);
  });

  // The account key names the server too, so a sign-in elsewhere finds an entry that is not its own.
  testWidgets('an entry added on another server goes', (tester) async {
    await start(tester, added: accountKeyFor(Uri.parse(_cabin), subject));
    // The restored sign-in names its household once its token is renewed; a return to Hub after
    // that reads the entry.
    await backgroundAndBack(tester);
    await until(tester, () => entry == null, 'the entry to go');
  });
}
