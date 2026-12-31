import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' as host;

const home = 'https://home.example.org';
const account = 'stube:identity:account:alex';
const household = 'stube:identity:household:flat';
const otherHousehold = 'stube:identity:household:cabin';

String _segment(Map<String, Object?> json) =>
    base64Url.encode(utf8.encode(jsonEncode(json))).replaceAll('=', '');

/// An unsigned access token with the household claim the server mints.
String accessFor(String household) =>
    'e30.${_segment({'sub': account, 'hh': household})}.sig';

class MemorySecrets implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

/// A signed-in [AccountSession] bound to [household].
Future<AccountSession> sessionFor(
  WidgetTester tester,
  Directory locks, {
  String householdId = household,
}) async {
  final server = Server(
    origin: Uri.parse(home),
    info: ServerInfo(name: 'Home', version: '0.1.0', modules: {}),
    metadata: OpenIdMetadata(
      issuer: Uri.parse(home),
      authorizationEndpoint: Uri.parse('$home/oauth/authorize'),
      tokenEndpoint: Uri.parse('$home/oauth/token'),
      jwksUri: Uri.parse('$home/.well-known/jwks.json'),
    ),
  );
  final tokens = TokenManager.forAccount(
    server: server.origin,
    accountId: account,
    secrets: MemorySecrets(),
    httpClient: http.Client(),
    tokenEndpoint: server.metadata!.tokenEndpoint,
    clientId: 'stube-app',
    lockDirectory: locks,
  );
  await tester.runAsync(
    () => tokens.adopt(
      TokenSet(
        accessToken: accessFor(householdId),
        refreshToken: 'refresh',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['photos:read'],
      ),
      SignedInAccount(
        subject: account,
        sessionId: 'session-1',
        household: household,
      ),
      server: server.origin,
    ),
  );
  return AccountSession(
    record: AccountRecord(server: Uri.parse(home), accountId: account),
    server: server,
    tokens: tokens,
  );
}

/// What a native module is given, with only the members these tests read.
class FakeContext implements host.NativeModuleContext {
  FakeContext({
    this.accountId = account,
    this.householdId = household,
    this.moduleId = 'photos',
  });

  final String? accountId;
  final String householdId;
  final String moduleId;
  final _done = Completer<void>();

  /// Ends the mount, as sign-out or a household switch does.
  void end() => _done.complete();

  /// Every count the module put on its window.
  final badges = <int?>[];

  @override
  host.WindowHandle get window => _FakeWindow(badges);

  @override
  host.ModuleInfo get module => host.ModuleInfo(id: moduleId, version: '0.1.0');

  @override
  host.SessionInfo get session => host.SessionInfo(
    kind: host.SessionKind.user,
    accountId: accountId,
    householdId: householdId,
    role: 'member',
    displayName: 'Alex',
    locale: 'en',
    timeZone: 'UTC',
    scopes: const ['photos:read'],
  );

  @override
  Future<void> get disposed => _done.future;

  @override
  final host.ModuleRoute route = const host.ModuleRoute(path: '/');

  @override
  Stream<host.ModuleRoute> get routeChanges => const Stream.empty();

  @override
  void navigate(String path, {bool replace = false}) {}

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      throw UnimplementedError('${invocation.memberName} is not used here');
}

class _FakeWindow implements host.WindowHandle {
  _FakeWindow(this.badges);

  final List<int?> badges;

  @override
  void setBadge(int? count) => badges.add(count);

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      throw UnimplementedError('${invocation.memberName} is not used here');
}

/// The Photos routes the Library reads, answered for one household.
class PhotosServer {
  final requests = <http.Request>[];
  final heldMonth = <String, Completer<void>>{};

  /// How many albums of the account's own have something new.
  var newAlbums = 0;

  http.Client get client => _Client(this);
}

class _Client extends http.BaseClient {
  _Client(this.server);
  final PhotosServer server;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final plain = request as http.Request;
    server.requests.add(plain);
    final path = request.url.path;
    http.Response answer;
    if (path == '/.well-known/stube') {
      answer = _json({
        'name': 'Home',
        'version': '0.1.0',
        'modules': <Object?>[],
        'links': {
          'openid-configuration': '$home/.well-known/openid-configuration',
        },
        'search': {
          'source_types': ['photos/asset'],
        },
      });
    } else if (path == '/api/photos/v1/timeline/buckets') {
      answer = _json({
        'buckets': [
          {'count': 1, 'etag': 'july', 'key': '2026-07'},
        ],
      });
    } else if (path.startsWith('/api/photos/v1/timeline/buckets/')) {
      final gate = server.heldMonth[path.split('/').last];
      if (gate != null) await gate.future;
      answer = _json({
        'items': [
          {
            'archived': false,
            'favourite': false,
            'has_motion': false,
            'id': 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
            'kind': 'photo',
            'taken_local': '2026-07-05T10:00:00',
            'thumb_v': 'v1',
          },
        ],
      });
    } else if (path == '/api/photos/v1/albums') {
      answer = _json({
        'items': [
          if (request.url.queryParameters['filter'] == 'owned')
            for (var i = 1; i <= server.newAlbums; i++)
              {
                'count': 1,
                'description': '',
                'id':
                    'stube:photos:album:00000000-0000-7000-8000-00000000000$i',
                'new_count': i,
                'owner':
                    'stube:core:account:00000000-0000-7000-8000-00000000000a',
                'role': 'owner',
                'shared': true,
                'title': 'Album $i',
                'updated_at': '2026-01-01T00:00:00Z',
              },
        ],
        'next_cursor': null,
      });
    } else {
      answer = http.Response('', 404);
    }
    return http.StreamedResponse(
      Stream.value(answer.bodyBytes),
      answer.statusCode,
      headers: answer.headers,
      request: request,
    );
  }

  http.Response _json(Object body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );
}
