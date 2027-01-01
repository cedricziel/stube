import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/general_storage.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:jose_plus/jose.dart';
import 'package:stube_core/flutter.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

const home = 'https://home.example.org';
const subject = 'stube:identity:account:alex';
const refreshToken = 'refresh-SECRET-1';
const accessToken = 'access-SECRET-1';
const callback = 'dev.stube.general.auth:/oauth/callback';

/// A keystore in memory that can be made to fail.
class FakeSecrets implements SecretStore {
  final values = <String, String>{};
  bool failReads = false;
  bool failDeletes = false;
  bool failWrites = false;

  /// How many times a secret was read; a refused start must leave it at zero.
  int reads = 0;

  /// Reads wait for this, as a slow keychain makes them.
  Completer<void>? holdReads;

  @override
  Future<String?> read(String key) async {
    reads++;
    await holdReads?.future;
    if (failReads) throw StateError('keystore unavailable');
    return values[key];
  }

  @override
  Future<void> write(String key, String value) async {
    if (failWrites) throw StateError('keystore unavailable');
    values[key] = value;
  }

  @override
  Future<void> delete(String key) async {
    if (failDeletes) throw StateError('keystore unavailable');
    values.remove(key);
  }
}

/// A server with validated sign-in configuration, as the registry stores it.
Server serverAt(String origin, {String name = 'Home', bool revokes = false}) =>
    Server(
      origin: Uri.parse(origin),
      info: ServerInfo(
        name: name,
        version: '0.1.0',
        modules: {
          for (final id in ['files', 'photos', 'music'])
            id: ModuleInfo(id: id, version: '0.1.0', apiBase: '/api/$id/v1'),
        },
      ),
      metadata: OpenIdMetadata(
        issuer: Uri.parse(origin),
        authorizationEndpoint: Uri.parse('$origin/oauth/authorize'),
        tokenEndpoint: Uri.parse('$origin/oauth/token'),
        jwksUri: Uri.parse('$origin/.well-known/jwks.json'),
        revocationEndpoint: revokes ? Uri.parse('$origin/oauth/revoke') : null,
      ),
    );

SignInSucceeded signedIn({String name = 'Alex'}) => SignInSucceeded(
  tokens: TokenSet(
    accessToken: accessToken,
    refreshToken: refreshToken,
    expiresAt: DateTime.now().add(const Duration(hours: 1)),
    scopes: const ['openid'],
  ),
  account: SignedInAccount(
    subject: subject,
    sessionId: 'session-1',
    name: name,
    household: 'stube:identity:household:h1',
  ),
);

/// A phone's app folder in a temp directory, standing for an earlier run.
class Phone {
  Phone._(this.support);

  static Future<Phone> create() async =>
      Phone._(await Directory.systemTemp.createTemp('stube-general-app'));

  final Directory support;
  final secrets = FakeSecrets();

  Directory get root =>
      Directory('${support.path}/${AppStorage.directoryName}');

  Directory get accounts =>
      Directory('${root.path}/${AppStorage.accountsDirectoryName}');

  AccountSessions sessions() => AccountSessions(
    base: accounts,
    secrets: secrets,
    hooks: const AccountSignOutHooks.none(),
    httpClient: MockClient((_) async => http.Response('{}', 404)),
  );

  /// Saves the server and, unless [signIn] is false, signs an account in to it.
  Future<AccountSession?> seed({bool signIn = true}) async {
    await accounts.create(recursive: true);
    await FileServerStorage(File('${root.path}/servers.json'))
        .save([serverAt(home)]);
    if (!signIn) return null;
    final result = await sessions().adopt(serverAt(home), signedIn());
    return (result as SessionAdopted).session;
  }

  File get accountsFile => File('${accounts.path}/accounts.json');

  /// Files under the app folder with their contents, to see what a start wrote.
  Map<String, String> files() => {
    if (root.existsSync())
      for (final e in root.listSync(recursive: true))
        if (e is File) e.path.substring(root.path.length): e.readAsStringSync(),
  };

  Future<void> dispose() => support.delete(recursive: true);

  Future<AppStorage> open() =>
      openGeneralStorage(supportDirectory: () async => support);
}

/// Sets the platform for this test and puts it back before the framework checks.
void platform(TargetPlatform value) {
  debugDefaultTargetPlatformOverride = value;
  addTearDown(() => debugDefaultTargetPlatformOverride = null);
}

/// Real file and lock I/O does not run under the test clock; run it outside.
Future<T> real<T>(WidgetTester tester, Future<T> Function() action) async =>
    (await tester.runAsync(action)) as T;

const _settleRounds = 80;
const _settleFor = Duration(seconds: 8);

/// Lets real I/O finish, one short real wait at a time, until [done] holds; by default until
/// nothing is loading.
///
/// It gives up quietly after [_settleRounds] rounds. With [done] it also waits [_settleFor] of
/// real time first, because rounds alone end too early for the real I/O of a busy machine.
/// Without it a page that keeps loading would always use that up, and what the test looks for,
/// such as a snack bar, would be gone.
Future<void> settle(WidgetTester tester, {bool Function()? done}) async {
  bool finished() =>
      done?.call() ?? find.byType(StubeLoading).evaluate().isEmpty;
  final clock = Stopwatch()..start();
  for (
    var i = 0;
    i < _settleRounds || (done != null && clock.elapsed < _settleFor);
    i++
  ) {
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump(const Duration(milliseconds: 50));
    if (finished()) {
      await tester.pump(const Duration(milliseconds: 400));
      return;
    }
  }
}

/// Like [settle], but a wait on a real signal that fails loudly: it keeps waiting, in real time,
/// for [done] and, if [timeout] passes first, fails naming [what] it waited for, never returns
/// quietly with the signal missing. Use it where the test then asserts on what it waited for.
Future<void> settleOrFail(
  WidgetTester tester, {
  required bool Function() done,
  required String what,
  Duration timeout = const Duration(seconds: 20),
}) async {
  final clock = Stopwatch()..start();
  while (!done()) {
    if (clock.elapsed > timeout) {
      fail('timed out after ${timeout.inSeconds} s waiting for $what');
    }
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump(const Duration(milliseconds: 50));
  }
  await tester.pump(const Duration(milliseconds: 400));
}

String _base64Url(List<int> bytes) =>
    base64UrlEncode(bytes).replaceAll('=', '');

String _segment(Map<String, Object?> json) =>
    _base64Url(utf8.encode(jsonEncode(json)));

/// An ID token of [home] for [account], as the token endpoint signs it.
String signedIdToken(
  JsonWebKey key, {
  required String? nonce,
  String account = subject,
  String issuer = home,
}) {
  final expiry = DateTime.now().add(const Duration(minutes: 10));
  final input =
      '${_segment({'alg': 'RS256', 'typ': 'JWT', 'kid': key.keyId})}.'
      '${_segment({'iss': issuer, 'aud': appClientId, 'sub': account, 'sid': 'session-1', 'name': 'Alex', 'exp': expiry.millisecondsSinceEpoch ~/ 1000, 'nonce': nonce})}';
  final signature = key.sign(utf8.encode(input), algorithm: 'RS256');
  return '$input.${_base64Url(signature)}';
}

/// The browser: records the authorization request and answers with a callback.
class FakeBrowser implements BrowserAuthenticator {
  /// Answers a callback built from the request, as the server's page would.
  Uri? Function(Uri request) answer = approve;

  /// Every authorization request the app opened.
  final opened = <Uri>[];

  /// A person who approved: the code, the app's own `state` and the server's `iss`.
  static Uri approve(Uri request) => Uri.parse(callback).replace(
    queryParameters: {
      'code': 'code-1',
      'state': request.queryParameters['state']!,
      'iss': home,
    },
  );

  /// A person who closed the browser.
  static Uri? close(Uri request) => null;

  @override
  Future<Uri?> authenticate(Uri authorizationUrl) async {
    opened.add(authorizationUrl);
    return answer(authorizationUrl);
  }
}

/// A Stube server that discovers, publishes its keys and mints tokens for [subject].
class FakeServer {
  FakeServer(this.key);

  final JsonWebKey key;

  /// The notices `GET /api/v1/notifications` lists. Null is a server without the list.
  List<Map<String, Object?>>? notifications;

  /// The `Accept-Language` of each request for the notices.
  final noticeLanguages = <String?>[];

  /// The language of the account; null is a server that cannot be asked.
  String? language;

  /// The bodies of the changes to the account.
  final accountChanges = <Object?>[];

  /// The browser whose last request holds the `nonce` the ID token must echo.
  set browser(FakeBrowser value) => _browser = value;
  FakeBrowser? _browser;

  /// Every path the app asked of the server, in order.
  final paths = <String>[];

  /// What `GET /api/v1/household/modules` returns while [modulesStatus] is 200; a test changes it
  /// between two refreshes.
  List<Map<String, Object?>> modules = [];

  /// The status the module list answers with; anything but 200 is a problem document.
  int modulesStatus = 200;
  Future<void>? modulesDelay;

  /// The server ended the sign-in: a refresh answers `invalid_grant`.
  var signInEnded = false;

  /// The `Authorization` header of every module-list request, in order.
  final moduleAuthorizations = <String?>[];

  http.Client get client => MockClient((request) async {
    paths.add(request.url.path);
    final origin = request.url.origin;
    switch (request.url.path) {
      case '/.well-known/stube':
        return _json({
          'name': 'Home',
          'version': '0.1.0',
          'public_url': origin,
          if (notifications != null)
            'notifications': {'href': '/api/v1/notifications'},
          'modules': [
            {'id': 'files', 'version': '0.1.0', 'api': '/api/files/v1'},
            {'id': 'photos', 'version': '0.1.0', 'api': '/api/photos/v1'},
          ],
          'links': {
            'openid-configuration': '$origin/.well-known/openid-configuration',
          },
        });
      case '/.well-known/openid-configuration':
        return _json({
          'issuer': origin,
          'authorization_endpoint': '$origin/oauth/authorize',
          'token_endpoint': '$origin/oauth/token',
          'jwks_uri': '$origin/.well-known/jwks.json',
        });
      case '/.well-known/jwks.json':
        return _json({
          'keys': [key.toJson()],
        });
      case '/oauth/token'
          when signInEnded &&
              request.bodyFields['grant_type'] == 'refresh_token':
        return http.Response('{"error":"invalid_grant"}', 400);
      case '/oauth/token':
        return _json(_tokens());
      case '/api/v1/me' when request.method == 'PATCH':
        final change = jsonDecode(request.body) as Map<String, Object?>;
        accountChanges.add(change);
        language = change['language'] as String?;
        return _json({
          'id': 'stube:identity:account:alex',
          'username': 'alex',
          'display_name': 'Alex',
          'email': null,
          'email_verified': false,
          'instance_admin': false,
          'language': language,
        });
      case '/api/v1/me/session' when language != null:
        return _json({
          'kind': 'user',
          'account_id': 'stube:identity:account:alex',
          'client_id': 'stube-app',
          'household_id': 'stube:identity:household:h1',
          'language': language,
          'role': 'member',
          'scopes': ['core:read'],
        });
      case '/api/v1/me/households':
        return _json({
          'items': [
            {
              'id': 'stube:identity:household:h1',
              'name': 'Flat',
              'role': 'member',
              'current': true,
            },
          ],
        });
      case '/api/v1/notifications':
        noticeLanguages.add(request.headers['accept-language']);
        return _json({
          'items': notifications,
          'unread_count': notifications!.length,
        });
      case '/api/v1/household/modules':
        moduleAuthorizations.add(request.headers['authorization']);
        if (modulesDelay != null) await modulesDelay;
        if (modulesStatus != 200) {
          final (type, title) = switch (modulesStatus) {
            401 => ('unauthenticated', 'Unauthenticated'),
            403 => ('forbidden', 'Forbidden'),
            _ => ('unavailable', 'Unavailable'),
          };
          return http.Response(
            jsonEncode({
              'type': 'urn:stube:problem:$type',
              'title': title,
              'status': modulesStatus,
            }),
            modulesStatus,
            headers: {'content-type': 'application/problem+json'},
          );
        }
        return _json({'items': modules});
    }
    return http.Response('', 404);
  });

  Map<String, Object?> _tokens() {
    // A renewal has no browser and gets no ID token.
    final nonce = _browser?.opened.last.queryParameters['nonce'];
    final idToken = _browser == null ? null : signedIdToken(key, nonce: nonce);
    return {
      'access_token':
          'e30.${_segment({'sub': subject, 'sid': 'session-1', 'hh': 'stube:identity:household:h1'})}.sig',
      'refresh_token': refreshToken,
      'id_token': ?idToken,
      'token_type': 'Bearer',
      'expires_in': 3600,
      'scope': 'openid profile offline_access core:read core:write',
    };
  }

  http.Response _json(Object body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );
}

/// One entry of `GET /api/v1/household/modules`; a module without [nav] has no navigation entry
/// and a module that is not [enabled] has no surface.
Map<String, Object?> module(
  String id, {
  String? name,
  String icon = 'folder',
  bool enabled = true,
  bool nav = true,
}) => {
  'id': id,
  'version': '0.1.0',
  if (nav && name != null) 'name': name,
  'protocols': <String>[],
  'enabled': enabled,
  if (enabled)
    'surface': {
      if (nav) 'nav': {'name': name ?? id, 'icon': icon},
      'routes': <String>[],
      'open_with': <Object>[],
      'share_targets': <Object>[],
    },
};

/// The server's module list, changed by a test between two refreshes.
class ModuleList {
  bool instanceAdmin = false;
  Map<String, Object?>? backupReport;
  List<Map<String, Object?>> items = [];
  int status = 200;

  /// What [status] becomes once a module was turned on.
  int statusAfterTurnOn = 200;
  String problem = 'forbidden';
  final requests = <http.Request>[];

  http.Client get client => MockClient((request) async {
    // Hub's own count of new albums, the only read that asks for 100 to a page:
    // it stays out of [requests], which follow the module list.
    if (request.url.path == '/api/photos/v1/albums' &&
        request.url.queryParameters['limit'] == '100') {
      return http.Response(
        '{"items":[],"next_cursor":null}',
        200,
        headers: {'content-type': 'application/json'},
      );
    }
    requests.add(request);
    if (request.url.path == '/api/v1/me') {
      return http.Response(
        jsonEncode({'instance_admin': instanceAdmin}),
        200,
        headers: {'content-type': 'application/json'},
      );
    }
    if (request.url.path == '/api/v1/system/backup') {
      return http.Response(
        jsonEncode(
          backupReport ??
              {
                'type': 'urn:stube:problem:forbidden',
                'title': 'Forbidden',
                'status': 403,
              },
        ),
        backupReport == null ? 403 : 200,
        headers: {
          'content-type': backupReport == null
              ? 'application/problem+json'
              : 'application/json',
        },
      );
    }
    // Turning a module on answers with the module as it is now.
    const toggle = '/api/v1/household/modules/';
    if (request.method == 'PUT' && request.url.path.startsWith(toggle)) {
      final id = request.url.path.substring(toggle.length);
      final on = module(id, name: '${id[0].toUpperCase()}${id.substring(1)}');
      items = [for (final item in items) item['id'] == id ? on : item];
      status = statusAfterTurnOn;
      return http.Response(
        jsonEncode(on),
        200,
        headers: {'content-type': 'application/json'},
      );
    }
    if (status != 200) {
      return http.Response(
        jsonEncode({
          'type': 'urn:stube:problem:$problem',
          'title': problem,
          'status': status,
        }),
        status,
        headers: {'content-type': 'application/problem+json'},
      );
    }
    return http.Response(
      jsonEncode({'items': items}),
      200,
      headers: {'content-type': 'application/json'},
    );
  });
}

/// Goes on from a first launch's welcome to the address form.
Future<void> passWelcome(WidgetTester tester) async {
  final connect = find.text('Connect to your Stube');
  await settleOrFail(
    tester,
    done: () => connect.evaluate().isNotEmpty,
    what: 'the welcome',
  );
  await tester.tap(connect);
  await tester.pumpAndSettle();
}
