import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:jose_plus/jose.dart';
import 'package:stube_core/stube_core.dart';

import 'fixture.dart';

/// The routes Files declares to clients, as `server/crates/stube-files/src/lib.rs` lists them.
const filesRoutes = <String>[
  '/files',
  '/files/space/{id}',
  '/files/folder/{id}',
  '/files/file/{id}',
  '/files/trash/{space}',
  '/files/shared',
  '/files/mounts',
  '/files/save',
];

const homeId = 'stube:core:household:home';
const cabinId = 'stube:core:household:cabin';

String _segment(Map<String, Object?> json) =>
    base64Url.encode(utf8.encode(jsonEncode(json))).replaceAll('=', '');

/// An access token the way the server mints it: unsigned here, with the household claim.
/// [fresh] says that the person signed in just now, which the server reads from the grant.
String accessFor(
  String household, {
  String account = subject,
  bool fresh = false,
}) =>
    'e30.${_segment({'sub': account, 'hh': household, if (fresh) 'fresh': 'yes'})}.sig';

/// One module of a household's `GET /household/modules`.
Map<String, Object?> navModule(
  String id,
  String name, {
  String icon = 'grid',
  String? german,
  List<String> routes = const [],
}) => {
  'id': id,
  'name': name,
  if (german != null) 'names': {'de': german},
  'version': '0.1.0',
  'protocols': <String>[],
  'enabled': true,
  'surface': {
    'nav': {
      'name': name,
      'icon': icon,
      if (german != null) 'names': {'de': german},
    },
    'routes': routes,
    'open_with': <Object>[],
    'share_targets': <Object>[],
  },
};

/// Turns [id] on with a web bundle in every household and adds the manifest entry the server
/// declares for it. Returns the manifest entry so a test can revoke or hide it later.
Map<String, Object?> bundledModule(
  HouseholdServer server,
  String id,
  String name, {
  required String icon,
  required List<String> routes,
  String? german,
  bool authorized = true,
  String contract = '^1',
}) {
  final module = navModule(
    id,
    name,
    icon: icon,
    german: german,
    routes: routes,
  );
  for (final household in [homeId, cabinId]) {
    server.modules[household] = [module];
  }
  final entry = <String, Object?>{
    'id': id,
    'version': '0.1.0',
    'authorized': authorized,
    'surface': {
      'nav': {
        'name': name,
        'icon': icon,
        if (german != null) 'names': {'de': german},
      },
      'routes': routes,
      'open_with': <Object>[],
      'share_targets': <Object>[],
    },
    'bundle': {
      'entry': '/ui/modules/$id/index.js',
      'css': <String>[],
      'contract': contract,
      'runtime': 'shared',
      'windows': {'multi': false},
      'backgrounds': <Object>[],
      'accepts': <String>[],
    },
    'content_reads': <String>[],
  };
  server.extraManifestModules.add(entry);
  return entry;
}

/// Notes as the `apps` of the Files surface names it.
const notesApp = <String, Object?>{
  'id': 'notes',
  'nav': {'name': 'Notes', 'icon': 'file-text'},
  'routes': ['/notes'],
};

/// One row of `GET /household/members`.
Map<String, Object?> rosterMember(
  String id,
  String username,
  String name,
  String role,
) => {
  'id': id,
  'kind': 'person',
  'username': username,
  'display_name': name,
  'email': 'hidden@example.test',
  'role': role,
};

/// One row of `GET /me/app-passwords`.
Map<String, Object?> appPassword(
  String id,
  String name,
  String app, {
  String household = homeId,
  String? used,
  List<String> others = const [],
}) => {
  'id': id,
  'name': name,
  'household_id': household,
  'scopes': [
    for (final id in [app, ...others]) ...['$id:read', '$id:write'],
  ],
  'created_at': '2026-11-02T08:00:00Z',
  'last_used_at': used,
};

/// A Stube server for an account that belongs to several households: it answers every request
/// for the household its bearer token is bound to, and moves the token with `token-exchange`.
class HouseholdServer {
  /// The households the account belongs to, by id.
  final members = <String, String>{homeId: 'Flat', cabinId: 'Cabin'};

  /// The enabled modules each household has.
  final modules = <String, List<Map<String, Object?>>>{
    homeId: [navModule('files', 'Files', icon: 'folder')],
    cabinId: [
      navModule('music', 'Music', icon: 'music'),
      navModule('notes', 'Notes', icon: 'file-text'),
    ],
  };

  /// Every request the app made, with the household its token was bound to.
  final requests = <({String path, String? household})>[];

  /// The households the app asked to switch to, in order.
  final exchanges = <String>[];

  /// Answers the next `GET /household/modules` only once this completes.
  Completer<void>? holdNextModules;

  /// Answers the next token exchange only once this completes.
  Completer<void>? holdExchange;

  /// What the token endpoint answers a token exchange with, when it is not a success.
  ({int status, String error})? exchangeRefusal;

  /// A problem status for `GET /me/households`, or null to list them.
  int? householdsStatus;

  /// Optional refusal of the current household roster.
  int? rosterStatus;

  /// Refuses the roster only once a member was removed.
  int? rosterStatusAfterRemoval;

  /// Hold a roster read across repeated reload gestures.
  Completer<void>? holdRoster;

  /// Active household role.
  String householdRole = 'member';

  /// The members of Flat. The first row is the signed-in account.
  final roster = <Map<String, Object?>>[
    rosterMember(subject, 'alex', 'Alex Lake', 'admin'),
  ];

  /// The ids the app asked to remove.
  final removals = <String>[];

  /// Optional refusal of a member removal.
  int? removeStatus;

  /// Number of removals applied whose reply is lost.
  int lostRemoves = 0;

  /// Member sign-outs the server applied, with the choice about app passwords.
  final signOuts = <({String id, bool revokeApps})>[];

  /// Member sign-outs the app asked for, applied or not, by whether the sign-in was fresh.
  final signOutRequests = <bool>[];

  /// The sign-in of the app's own session is from the last 10 minutes.
  bool recentSignIn = false;

  /// The server never accepts a sign-in as recent enough.
  bool neverFresh = false;

  /// Optional refusal of a member sign-out.
  int? signOutStatus;

  /// Number of member sign-outs applied whose reply is lost.
  int lostSignOuts = 0;

  /// Signs ID tokens, and the browser and person a fresh sign-in comes from.
  JsonWebKey? key;
  FakeBrowser? browser;
  String freshAccount = subject;

  /// The account's app passwords, and the keys and sign-ins that created some.
  final appPasswords = <Map<String, Object?>>[];
  final passwordRequests = <({String? key, bool fresh, Object? body})>[];

  /// The requests for a link that sets up a device.
  final setupRequests = <({bool fresh, Object? body})>[];

  /// Optional refusal of a link that sets up a device.
  int? setupStatus;

  /// Optional refusal of a new app password or of a revocation.
  int? passwordStatus, revokePasswordStatus;

  /// Number of answered app password creations whose reply is lost.
  int lostPasswords = 0;

  /// Answers the creation of an app password only once this completes.
  Completer<void>? holdPassword;

  final _passwordsByKey = <String?, Map<String, Object?>>{};

  /// What discovery gives as the server's address.
  String publicUrl = home;

  /// A problem status for a sign-in of the system's file access, or null to give a code.
  int? filesPlaceStatus;

  /// Answers such a sign-in only once this completes.
  Completer<void>? holdFilesPlace;

  /// The households the codes were given for.
  final filesPlaceCodes = <String?>[];

  /// A problem status for a sign-in of the Watch, or null to give a code.
  int? watchStatus;

  /// Answers such a sign-in only once this completes.
  Completer<void>? holdWatch;

  /// The households the Watch's codes were given for.
  final watchCodes = <String?>[];

  /// Answers a revocation only once this completes.
  Completer<void>? holdRevocation;

  /// The tokens the app revoked.
  final revokedTokens = <String>[];

  /// The server ended every sign-in for the household, as when the account left it: requests
  /// and token refreshes are refused.
  bool left = false;

  /// Response to invitation creation.
  int? inviteStatus;

  /// Synthetic invitation for a single recipient.
  String inviteUrl = '$home/invite/test-link';

  /// Attempt keys for identical member requests.
  final inviteKeys = <String?>[];

  /// Number of creation responses lost in transit.
  int lostInvites = 0;

  /// Simulates suspension during invitation creation.
  void Function()? onInvite;

  /// Invitations the list returns, by id. The url must never reach the screen.
  final pendingInvites = <String, Map<String, Object?>>{};

  /// Optional refusal of the pending list or of a revocation.
  int? pendingStatus, revokeStatus;

  /// Number of revocations applied whose reply is lost.
  int lostRevokes = 0;

  /// The ids the app asked to revoke.
  final revoked = <String>[];

  /// Optional refusal of the session list.
  int? listSessionsStatus;

  /// Optional refusal of another session’s deletion.
  int? endSessionStatus;

  /// Authenticated attempts to end the web session.
  int get sessionDeletes => deleteKeys.length;

  /// Keys sent on initial deletion and any transport retry.
  final deleteKeys = <String?>[];

  /// Lose both responses after committing sign-out.
  bool loseDeleteResponses = false;

  /// A second web sign-in, distinguishable by its date.
  bool sameClient = false;

  /// Whether the web session is still active.
  bool otherSignedIn = true;

  /// A problem status for `GET /household/modules`, or null to list them.
  int? modulesStatus;

  /// Whether the manifest authorizes the session for Files.
  bool filesAuthorized = true;

  /// What Files declares in `surface.share_targets`.
  List<Map<String, Object?>> filesShareTargets = [];

  /// Other enabled modules the manifest lists after Files, as the server serves them.
  final extraManifestModules = <Map<String, Object?>>[];

  /// The web contract range of Files' bundle in the manifest, or null for a module with no bundle.
  String? filesBundleContract = '^1';

  /// A problem status for `POST /bff/handoff`, or null to issue a code.
  int? handoffStatus;

  /// The handoff codes issued so far, each with the household its bearer was bound to.
  final handoffs = <String?>[];

  /// The household each `GET /ui/manifest` was read for.
  final manifestReads = <String?>[];

  /// The objects each household can see, by global id, as `POST /objects/resolve` summarizes them.
  final objects = <String, Map<String, Map<String, Object?>>>{};

  /// The id lists `POST /objects/resolve` was asked, each with the household its token was bound to.
  final resolves = <({List<String> ids, String? household})>[];

  /// A problem status for `POST /objects/resolve`, or null to answer.
  int? resolveStatus;

  /// Answers the next `POST /objects/resolve` only once this completes.
  Completer<void>? holdNextResolve;

  /// The file content each household can read, by module-local file UUID.
  final contents = <String, Map<String, List<int>>>{};

  /// Every `GET /api/files/v1/files/{id}/content`: the file, the household its token was bound to
  /// and whether it carried a bearer token.
  final contentReads = <({String id, String? household, bool bearer})>[];

  /// A problem status for the content route, or null to answer.
  int? contentStatus;

  /// Answers the next content request only once this completes.
  Completer<void>? holdNextContent;

  /// Answers the next `POST /bff/handoff` only once this completes.
  Completer<void>? holdNextHandoff;

  /// The manifest as the server serves it to [household].
  Map<String, Object?> manifestFor(String? household) => {
    'build': 'b1',
    'contract': '1.1.0',
    'household': {'id': household, 'name': members[household] ?? 'Home'},
    'import_map': {'imports': <String, Object?>{}},
    'modules': [
      {
        'id': 'files',
        'version': '0.1.0',
        'authorized': filesAuthorized,
        'surface': {
          'nav': {'name': 'Files', 'icon': 'folder'},
          'routes': filesRoutes,
          'open_with': [
            {'mime': '*/*', 'route': '/files/file/{id}'},
          ],
          'share_targets': filesShareTargets,
        },
        'bundle': filesBundleContract == null
            ? null
            : {
                'entry': '/ui/modules/files/index.js',
                'css': <String>[],
                'contract': filesBundleContract,
                'runtime': 'shared',
                'windows': {'multi': true},
                'backgrounds': <Object>[],
                'accepts': <String>[],
              },
        'content_reads': <String>[],
      },
      ...extraManifestModules,
    ],
    'system_apps': <String>[],
  };

  int modulesRequests() =>
      requests.where((r) => r.path.endsWith('/modules')).length;

  http.Client get client => MockClient((request) async {
    final bearer = request.headers['authorization']?.split(' ').last ?? '';
    final household = _claim(bearer);
    requests.add((path: request.url.path, household: household));
    if (request.url.path == '/oauth/revoke') {
      if (holdRevocation case final gate?) await gate.future;
      revokedTokens.add(request.bodyFields['token']!);
    }
    if (left) {
      return switch (request.url.path) {
        '/oauth/token' => http.Response('{"error":"invalid_grant"}', 400),
        '/oauth/revoke' => http.Response('', 200),
        _ => _problem(401),
      };
    }
    final content = RegExp(
      r'^/api/(?:files/v1/(?:files/([^/]+)/content|folders/([^/]+)/archive)'
      r'|calendar/v1/calendars/([^/]+)/export)$',
    ).firstMatch(request.url.path);
    if (content != null) {
      final id = content.groups([1, 2, 3]).nonNulls.single;
      contentReads.add((
        id: id,
        household: household,
        bearer: request.headers['authorization'] != null,
      ));
      final gate = holdNextContent;
      holdNextContent = null;
      if (gate != null) await gate.future;
      final status = contentStatus;
      if (status != null) return _problem(status);
      final bytes = contents[household]?[id];
      return bytes == null ? _problem(404) : http.Response.bytes(bytes, 200);
    }
    switch (request.url.path) {
      case '/api/v1/ui/manifest':
        manifestReads.add(household);
        return _json(manifestFor(household));
      case '/bff/handoff':
        final gate = holdNextHandoff;
        holdNextHandoff = null;
        if (gate != null) await gate.future;
        final status = handoffStatus;
        if (status != null) return _problem(status);
        handoffs.add(household);
        return http.Response(
          jsonEncode({'code': 'code-${handoffs.length}'}),
          201,
          headers: {'content-type': 'application/json'},
        );
      case '/oauth/revoke':
        return http.Response('', 200);
      case '/.well-known/jwks.json':
        return _json({
          'keys': [key!.toJson()],
        });
      case '/oauth/token'
          when request.bodyFields['grant_type'] == 'authorization_code':
        return _json({
          'access_token': accessFor(homeId, account: freshAccount, fresh: true),
          'refresh_token': 'fresh-refresh',
          'id_token': signedIdToken(
            key!,
            nonce: browser!.opened.last.queryParameters['nonce'],
            account: freshAccount,
          ),
          'expires_in': 900,
        });
      case '/oauth/token':
        return _exchange(request);
      case final path when path.endsWith('/sign-out'):
        if (household != homeId) return _problem(403);
        if (signOutStatus case final status?) return _problem(status);
        final fresh = _claim(bearer, 'fresh') != null;
        signOutRequests.add(fresh);
        if (neverFresh || !(fresh || recentSignIn)) {
          return _problem(401, type: 'step-up-required');
        }
        final body = jsonDecode(request.body) as Map<String, Object?>;
        signOuts.add((
          id: request.url.pathSegments[4],
          revokeApps: body['revoke_app_credentials']! as bool,
        ));
        if (lostSignOuts > 0) {
          lostSignOuts--;
          throw http.ClientException('Lost reply');
        }
        return http.Response('', 204);
      case '/.well-known/stube':
        return _json({
          'name': 'stube',
          'version': '1',
          'public_url': publicUrl,
          'modules': [
            for (final (id, protocol) in [
              ('calendar', 'caldav'),
              ('contacts', 'carddav'),
              ('tasks', 'caldav'),
            ])
              {
                'id': id,
                'version': '1',
                'api': '/api/$id/v1',
                'protocols': [protocol],
              },
          ],
        });
      case '/api/v1/me':
        return _json({'username': 'alex'});
      case '/api/v1/me/device-setups':
        final fresh = _claim(bearer, 'fresh') != null;
        setupRequests.add((fresh: fresh, body: jsonDecode(request.body)));
        if (setupStatus case final status?) return _problem(status);
        if (!(fresh || recentSignIn)) {
          return _problem(401, type: 'step-up-required');
        }
        return http.Response(
          jsonEncode({
            'url': '$home/device-setup#token-${setupRequests.length}',
            'qr_svg': '<svg/>',
            'expires_at': '2026-12-28T09:10:00Z',
          }),
          201,
          headers: {'content-type': 'application/json'},
        );
      case '/api/v1/me/app-passwords' when request.method == 'GET':
        return _json({'items': appPasswords, 'next_cursor': null});
      case '/api/v1/me/app-passwords':
        final fresh = _claim(bearer, 'fresh') != null;
        final body = jsonDecode(request.body) as Map<String, Object?>;
        passwordRequests.add((
          key: request.headers['idempotency-key'],
          fresh: fresh,
          body: body,
        ));
        if (passwordStatus case final status?) return _problem(status);
        final key = request.headers['idempotency-key'];
        // A repeated key gets its stored answer without another sign-in.
        if (!_passwordsByKey.containsKey(key)) {
          if (neverFresh || !(fresh || recentSignIn)) {
            return _problem(401, type: 'step-up-required');
          }
          final made = appPassword(
            'new-${_passwordsByKey.length}',
            body['name']! as String,
            'calendar',
            household: household!,
          );
          _passwordsByKey[key] = made;
          appPasswords.add(made);
        }
        final row = _passwordsByKey[key]!;
        await holdPassword?.future;
        if (lostPasswords > 0) {
          lostPasswords--;
          throw http.ClientException('Lost reply');
        }
        return _json({...row, 'password': 'stube_app_SECRET'});
      case final path
          when request.method == 'DELETE' &&
              path.startsWith('/api/v1/me/app-passwords/'):
        if (revokePasswordStatus case final status?) return _problem(status);
        appPasswords.removeWhere(
          (row) => row['id'] == request.url.pathSegments.last,
        );
        return http.Response('', 204);
      case '/api/v1/household':
        return _json({
          'id': household,
          'name': members[household],
          'created_at': '2025-01-03T10:00:00Z',
        });
      case '/api/v1/me/files-provider-sign-ins':
        if (holdFilesPlace case final gate?) await gate.future;
        if (filesPlaceStatus case final status?) return _problem(status);
        filesPlaceCodes.add(household);
        return _json({
          'code': 'place-code-${filesPlaceCodes.length}',
          'expires_in': 60,
          'server': home,
        });
      case '/api/v1/me/watch-sign-ins':
        if (holdWatch case final gate?) await gate.future;
        if (watchStatus case final status?) return _problem(status);
        watchCodes.add(household);
        return _json({
          'code': 'watch-code-${watchCodes.length}',
          'expires_in': 60,
          'server': 'https://public.example.org',
        });
      case '/api/v1/me/sessions':
        if (household != homeId || request.method != 'GET') {
          return _problem(403);
        }
        if (listSessionsStatus case final status?) return _problem(status);
        return _json({
          'items': [
            if (sameClient)
              {
                'id': '00000000-0000-7000-8000-000000000003',
                'client': 'Stube web',
                'household': 'Flat',
                'current': false,
                'created_at': '2025-01-03T10:00:00Z',
                'last_used_at': null,
                'ip': null,
              },
            for (final current in [true, if (otherSignedIn) false])
              {
                'id': current
                    ? '00000000-0000-7000-8000-000000000001'
                    : '00000000-0000-7000-8000-000000000002',
                'client': current ? 'Stube Hub' : 'Stube web',
                'household': 'Flat',
                'current': current,
                'created_at': '2026-03-10T10:00:00Z',
                'last_used_at': null,
                'ip': null,
              },
          ],
          'next_cursor': null,
        });
      case '/api/v1/me/sessions/00000000-0000-7000-8000-000000000002':
        if (household != homeId || request.method != 'DELETE') {
          return _problem(403);
        }
        deleteKeys.add(request.headers['idempotency-key']);
        if (endSessionStatus case final status?) return _problem(status);
        otherSignedIn = false;
        if (loseDeleteResponses) throw http.ClientException('Lost reply');
        return http.Response('', 204);
      case final path
          when request.method == 'DELETE' &&
              path.startsWith('/api/v1/household/invitations/'):
        if (household != homeId) return _problem(403);
        final id = request.url.pathSegments.last;
        revoked.add(id);
        if (revokeStatus case final status?) return _problem(status);
        pendingInvites.remove(id);
        if (lostRevokes > 0) {
          lostRevokes--;
          throw http.ClientException('Lost reply');
        }
        return http.Response('', 204);
      case '/api/v1/household/invitations':
        if (household != homeId) return _problem(403);
        if (request.method == 'GET') {
          if (pendingStatus case final status?) return _problem(status);
          return _json({
            'items': [...pendingInvites.values],
            'next_cursor': null,
          });
        }
        if (request.method != 'POST') return _problem(403);
        final body = jsonDecode(request.body) as Map<String, Object?>;
        if (body['role'] != 'member' ||
            body['max_uses'] != 1 ||
            body['expires_in_days'] != 7) {
          return _problem(400);
        }
        inviteKeys.add(request.headers['idempotency-key']);
        onInvite?.call();
        if (inviteStatus case final status?) return _problem(status);
        if (lostInvites > 0) {
          lostInvites--;
          throw http.ClientException('Lost reply');
        }
        return _json({'role': 'member', 'max_uses': 1, 'url': inviteUrl});
      case '/api/v1/household/members':
        if (household != homeId) return _problem(403);
        if (holdRoster case final gate?) await gate.future;
        if (rosterStatus case final status?) return _problem(status);
        if (rosterStatusAfterRemoval case final status?
            when removals.isNotEmpty) {
          return _problem(status);
        }
        return _json({'items': roster, 'next_cursor': null});
      case final path
          when request.method == 'DELETE' &&
              path.startsWith('/api/v1/household/members/'):
        if (household != homeId) return _problem(403);
        final id = request.url.pathSegments.last;
        removals.add(id);
        if (removeStatus case final status?) return _problem(status);
        roster.removeWhere((member) => member['id'] == id);
        left = id == subject;
        if (lostRemoves > 0) {
          lostRemoves--;
          throw http.ClientException('Lost reply');
        }
        return http.Response('', 204);
      case '/api/v1/me/households':
        final status = householdsStatus;
        if (status != null) return _problem(status);
        return _json({
          'items': [
            for (final entry in members.entries)
              {
                'id': entry.key,
                'name': entry.value,
                'role': householdRole,
                'current': entry.key == household,
              },
          ],
          'next_cursor': null,
        });
      case '/api/v1/objects/resolve':
        final ids = [
          for (final id
              in (jsonDecode(request.body) as Map<String, Object?>)['ids']!
                  as List<Object?>)
            id! as String,
        ];
        resolves.add((ids: ids, household: household));
        final gate = holdNextResolve;
        holdNextResolve = null;
        if (gate != null) await gate.future;
        final status = resolveStatus;
        if (status != null) return _problem(status);
        final visible = objects[household] ?? const {};
        return _json({
          'items': [
            for (final id in ids)
              if (visible[id] != null) visible[id],
          ],
          'not_found': [
            for (final id in ids)
              if (visible[id] == null) id,
          ],
        });
      case '/api/v1/household/modules':
        final gate = holdNextModules;
        holdNextModules = null;
        if (gate != null) await gate.future;
        final status = modulesStatus;
        if (status != null) return _problem(status);
        return _json({'items': modules[household] ?? <Object>[]});
    }
    return http.Response('', 404);
  });

  Future<http.Response> _exchange(http.Request request) async {
    final gate = holdExchange;
    holdExchange = null;
    if (gate != null) await gate.future;
    final target = request.bodyFields['household']!;
    exchanges.add(target);
    final refusal = exchangeRefusal;
    if (refusal != null) {
      return http.Response(
        jsonEncode({'error': refusal.error}),
        refusal.status,
        headers: {'content-type': 'application/json'},
      );
    }
    if (!members.containsKey(target)) {
      return http.Response(
        jsonEncode({'error': 'invalid_target'}),
        400,
        headers: {'content-type': 'application/json'},
      );
    }
    return _json({
      'access_token': accessFor(target),
      'refresh_token': 'refresh-for-$target-${exchanges.length}',
      'expires_in': 3600,
    });
  }

  static String? _claim(String token, [String name = 'hh']) {
    final parts = token.split('.');
    if (parts.length != 3) return null;
    final payload = jsonDecode(
      utf8.decode(base64Url.decode(base64Url.normalize(parts[1]))),
    ) as Map<String, dynamic>;
    return payload[name] as String?;
  }

  static http.Response _json(Object body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );

  static http.Response _problem(int status, {String? type}) => http.Response(
    jsonEncode({
      'type': switch (status) {
        _ when type != null => 'urn:stube:problem:$type',
        403 => 'urn:stube:problem:forbidden',
        401 => 'urn:stube:problem:unauthenticated',
        409 => 'urn:stube:problem:conflict',
        _ => 'urn:stube:problem:unavailable',
      },
      'title': 'problem',
      'status': status,
    }),
    status,
    headers: {'content-type': 'application/problem+json'},
  );
}

/// Signs an account in to [server] on [phone], bound to [household], through real
/// [AccountSessions]: its token manager is the one a household switch exchanges.
Future<({AccountSessions sessions, AccountSession session})> signInTo(
  Phone phone,
  http.Client client, {
  String household = homeId,
  String account = subject,
  AccountSignOutHooks hooks = const AccountSignOutHooks.none(),
  Duration signOutLockTimeout = const Duration(seconds: 5),
  bool revokes = false,
  List<String> moreScopes = const [],
}) async {
  await phone.accounts.create(recursive: true);
  await FileServerStorage(File('${phone.root.path}/servers.json'))
      .save([serverAt(home, revokes: revokes)]);
  final sessions = AccountSessions(
    base: phone.accounts,
    secrets: phone.secrets,
    hooks: hooks,
    httpClient: client,
    signOutLockTimeout: signOutLockTimeout,
  );
  final result = await sessions.adopt(
    serverAt(home, revokes: revokes),
    SignInSucceeded(
      tokens: TokenSet(
        accessToken: accessFor(household, account: account),
        refreshToken: refreshToken,
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: [
          'openid',
          'core:read',
          'files:read',
          'music:read',
          'contacts:read',
          ...moreScopes,
        ],
      ),
      account: SignedInAccount(
        subject: account,
        sessionId: 'session-1',
        name: 'Alex',
        household: household,
      ),
    ),
  );
  return (sessions: sessions, session: (result as SessionAdopted).session);
}

/// One visible object as `POST /objects/resolve` summarizes it.
Map<String, Object?> objectSummary(
  String id, {
  String type = 'files/file',
  String mime = 'text/plain',
  String deepLink = '',
}) => {
  'id': id,
  'type': type,
  'title': 'Report',
  'icon': 'file',
  'mime': mime,
  'updated_at': '2026-01-01T00:00:00Z',
  'deep_link': deepLink.isEmpty ? '/files/file/$id' : deepLink,
};
