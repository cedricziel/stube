import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/mac_enrollment.dart';
import 'package:general/mac_folder.dart';
import 'package:general/mac_stop.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/mac_journal.dart';
import 'package:stube_core/offline_draft.dart';
import 'package:stube_core/stube_core.dart';

import 'support/fixture.dart';

/// Runs only against a disposable server. From `clients/apps/general`:
/// `python3 ../../../scripts/live-server.py path/to/stube -- flutter test test/mac_stop_live_test.dart`
void main() {
  final live = Platform.environment['STUBE_LIVE'];

  test('closed_mac_stop_then_reconnect_keeps_both_drafts', () async {
    TestWidgetsFlutterBinding.ensureInitialized();
    // The test binding answers every request with 400 unless told otherwise.
    HttpOverrides.global = null;
    final server = _Server(
      jsonDecode(await File(live!).readAsString()) as Map<String, dynamic>,
    );
    addTearDown(server.web.close);
    final folder = await server.create('folders', {
      'parent': await server.home(),
      'name': 'Trip',
    });
    final file = await server.create('files', {
      'parent': folder,
      'name': 'Notes.txt',
      'blob': await server.blob('Original'),
    });

    final mac = await _Mac.create(server);
    addTearDown(mac.dispose);
    final binding = mac.pair(folder);
    final hub = await mac.open();
    final pairing = await MacEnrollment(
      hub.storage,
      hub.scope,
    ).enroll(binding, MacLabel.work);
    await hub.check();
    expect(mac.copy.readAsStringSync(), 'Original');
    expect(await server.state(folder, pairing.id), 'reported');

    // A send that never left, then one more save in another app.
    final verified = MacJournal.open(
      hub.storage,
      hub.scope,
      folder,
      binding['name']!,
      binding['identity']!,
    ).entries.single;
    await OfflineDraft.stage(
      MacStop.draft(hub.storage, hub.scope, mac.binding!, file),
      folder,
      verified,
      utf8.encode('Unsent draft'),
    );
    mac.copy.writeAsStringSync('Later local edit');
    hub.close();

    await server.replace(file, folder, 'Server change');
    await server.stop(folder, pairing.id);
    expect(await server.state(folder, pairing.id), 'stop_requested');

    final reopened = await mac.open();
    addTearDown(reopened.close);
    await reopened.check();

    expect(mac.binding, isNull);
    expect(mac.copy.readAsStringSync(), 'Later local edit');
    expect(mac.recovered(), ['Unsent draft']);
    expect(await server.content(file), 'Server change');
    expect(await server.state(folder, pairing.id), 'stopped');
    final path = _Server.path(folder, pairing.id);
    expect(reopened.requests, [
      'POST /oauth/token',
      'POST $path/contact',
      'GET $path',
      'POST $path/contact',
    ], reason: 'nothing else leaves, so no file can have moved');
  }, skip: live == null ? 'needs scripts/live-server.py' : false);
}

/// The member's browser session, which is another client than the Mac.
class _Server {
  _Server(this._live);
  final Map<String, dynamic> _live;
  final web = http.Client();
  int _keys = 0;

  String get origin => _live['origin'] as String;
  Map<String, dynamic> get session => _live['session'] as Map<String, dynamic>;
  Map<String, dynamic> get tokens => _live['hub'] as Map<String, dynamic>;

  Future<http.Response> send(
    String method,
    String path, {
    Object? body,
    Map<String, String> headers = const {},
  }) async {
    final request = http.Request(method, Uri.parse('$origin$path'))
      ..headers.addAll({
        'cookie': [
          for (final MapEntry(:key, :value)
              in (_live['cookies'] as Map).entries)
            '$key=$value',
        ].join('; '),
        'origin': origin,
        'sec-fetch-site': 'same-origin',
        'x-stube-csrf': session['csrf_token'] as String,
        if (method != 'GET') 'idempotency-key': '"live-${_keys++}"',
        if (body is Map) 'content-type': 'application/json',
        ...headers,
      });
    if (body is Map) request.body = jsonEncode(body);
    if (body is String) request.bodyBytes = utf8.encode(body);
    final answer = await http.Response.fromStream(await web.send(request));
    expect(answer.statusCode, lessThan(300), reason: '$method $path');
    return answer;
  }

  Future<Map<String, dynamic>> _json(
    String method,
    String path, [
    Object? body,
  ]) async =>
      jsonDecode((await send(method, path, body: body)).body)
          as Map<String, dynamic>;

  Future<String> home() async {
    final spaces = await _json('GET', '/api/files/v1/spaces');
    return (spaces['items'] as List).cast<Map<String, dynamic>>().firstWhere(
          (space) => space['kind'] == 'home',
        )['root']
        as String;
  }

  Future<String> create(String kind, Map<String, String> body) async =>
      (await _json('POST', '/api/files/v1/$kind', body))['id'] as String;

  Future<String> blob(String text) async {
    final answer = await send(
      'POST',
      '/api/v1/uploads',
      body: text,
      headers: {
        'upload-complete': '?1',
        'content-type': 'application/octet-stream',
      },
    );
    return (jsonDecode(answer.body) as Map)['blake3'] as String;
  }

  Future<void> replace(String file, String folder, String text) async {
    final hash = await blob(text);
    await send(
      'PUT',
      '/api/files/v1/files/${_uuid(file)}/content',
      body: {'blob': hash},
      headers: {'if-match': '"1"'},
    );
  }

  Future<String> content(String file) async =>
      (await send('GET', '/api/files/v1/files/${_uuid(file)}/content')).body;

  static String path(String folder, String id) =>
      '/api/files/v1/folders/${_uuid(folder)}/sync-pairings/$id';

  Future<String> state(String folder, String id) async =>
      (await _json('GET', path(folder, id)))['state'] as String;

  Future<void> stop(String folder, String id) =>
      send('POST', '${path(folder, id)}/stop');

  static String _uuid(String id) => id.split(':').last;
}

/// One Mac's disk and native preferences, which outlive every run of Hub.
class _Mac {
  _Mac._(this._server, this._phone, this.documents);

  static Future<_Mac> create(_Server server) async {
    final phone = await Phone.create();
    final documents = await Directory('${phone.support.path}/Documents')
        .create();
    final mac = _Mac._(server, phone, documents);
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(
          const MethodChannel('dev.stube.general/offline'),
          mac._native,
        );
    return mac;
  }

  final _Server _server;
  final Phone _phone;
  final Directory documents;
  Map<String, String>? binding;

  File get copy => File('${documents.path}/Stube-Test/Notes.txt');

  Map<String, String> pair(String folder) {
    Directory('${documents.path}/Stube-Test').createSync();
    return binding = {
      'source': 'Trip',
      'folder': folder,
      'name': 'Stube-Test',
      'identity': '1:2',
    };
  }

  /// The drafts that Stop put where the member can find them.
  List<String> recovered() => [
    for (final entry in documents.listSync().whereType<Directory>())
      if (entry.path.split('/').last.startsWith('Unsent-'))
        File('${entry.path}/Notes.txt').readAsStringSync(),
  ];

  /// The Swift side has its own test. This one keeps its file semantics.
  Future<Object?> _native(MethodCall call) async {
    final args = call.arguments as Map;
    switch (call.method) {
      case 'current':
        return binding;
      case 'markControlled':
        return binding = {
          ...binding!,
          'controlled': '1',
          'pairing': args['pairing'] as String,
        };
      case 'verify':
        return null;
      case 'install':
        if (!copy.existsSync()) {
          copy.writeAsBytesSync(args['bytes'] as List<int>);
        }
        return digest(copy.readAsBytesSync()) ==
            digest(args['bytes'] as Uint8List);
      case 'inspect':
        return copy.readAsBytesSync();
      case 'reviewSnapshot':
        return {
          'name': args['name'],
          'identity': '1:3',
          'bytes': copy.readAsBytesSync(),
        };
      case 'saveSibling':
        // Only a transfer that ignored the stop gets here.
        return true;
      case 'stop':
        expect(args['pairing'], binding!['pairing']);
        binding = null;
        return true;
      default:
        throw StateError(call.method);
    }
  }

  AccountSessions _sessions(http.Client client) => AccountSessions(
    base: _phone.accounts,
    secrets: _phone.secrets,
    hooks: const AccountSignOutHooks.none(),
    httpClient: client,
  );

  /// Starts Hub. A later start restores the account from the disk.
  Future<_Hub> open() async {
    final client = _Recorder();
    final sessions = _sessions(client);
    final about = serverAt(_server.origin);
    if (!_phone.accountsFile.existsSync()) {
      final tokens = _server.tokens;
      final account = _server.session;
      await _sessions(client).adopt(
        about,
        SignInSucceeded(
          tokens: TokenSet(
            accessToken: tokens['access_token'] as String,
            refreshToken: tokens['refresh_token'] as String,
            expiresAt: DateTime.now().add(
              Duration(seconds: tokens['expires_in'] as int),
            ),
            scopes: (tokens['scope'] as String).split(' '),
          ),
          account: SignedInAccount(
            subject: account['account_id'] as String,
            sessionId: 'live',
            name: 'Alex',
            household: account['household_id'] as String,
          ),
        ),
      );
    }
    final session = (await sessions.restore([about])).sessions.single;
    // The first refresh tells Hub which household is open.
    await session.tokens.accessTokenFor();
    return _Hub(sessions, session, documents, client);
  }

  Future<void> dispose() => _phone.dispose();
}

/// One run of Hub, from start to quit.
class _Hub {
  _Hub(this._sessions, this._session, this._documents, this._client);
  final AccountSessions _sessions;
  final AccountSession _session;
  final Directory _documents;
  final _Recorder _client;

  List<String> get requests => _client.requests;
  Directory get storage => _sessions.durableFor(_session);
  String get scope => digest(
    utf8.encode(
      jsonEncode([_session.record.accountKey, _session.tokens.household]),
    ),
  );

  late final _reconnect = MacReconnect(
    session: _session,
    household: _session.tokens.household!,
    storage: storage,
    documents: () async => _documents,
    httpClient: _client,
    isCurrent: () => true,
    onAuthenticationFailure: (_) async => fail('signed out'),
  );

  /// The check that ModuleShell runs on start and in the foreground.
  Future<void> check() => _reconnect.check();

  void close() {
    _reconnect.stop();
    _client.close();
  }
}

class _Recorder extends http.BaseClient {
  final _inner = http.Client();
  final requests = <String>[];

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    requests.add('${request.method} ${request.url.path}');
    return _inner.send(request);
  }

  @override
  void close() => _inner.close();
}
