// Cross-client evidence for published household apps: the owner publishes and
// manages the app on web while a second member edits the original inventory in
// Hub's real native Tables widget over HTTP.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/modules/native_modules.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/page_bar.dart';

/// Runs only against a disposable server with two members and Tables opted in.
/// From `clients/apps/general`:
///
/// ```
/// STUBE_LIVE_HOST=localhost STUBE_LIVE_MEMBERS=2 STUBE_LIVE_TABLES=1 \
///   python3 ../../../scripts/live-server.py path/to/stube -- \
///   flutter test test/household_apps_live_test.dart
/// ```
void main() {
  final livePath = Platform.environment['STUBE_LIVE'];
  final liveTables = Platform.environment['STUBE_LIVE_TABLES'] == '1';

  testWidgets('web_owner_hub_editor_published_inventory', (tester) async {
    TestWidgetsFlutterBinding.ensureInitialized();
    // The Flutter test binding answers HTTP with 400 unless real sockets are restored.
    HttpOverrides.global = null;

    final path = livePath!;
    final root = _repoRoot();
    final live = (await tester.runAsync(() async {
      final raw =
          jsonDecode(await File(path).readAsString()) as Map<String, dynamic>;
      expect(raw['other'], isNotNull, reason: 'run with STUBE_LIVE_MEMBERS=2');
      return _Live.open(raw);
    }))!;
    addTearDown(live.close);
    final other = live.other;

    late String tableId;
    late String rowId;
    late String nameField;
    late String locationField;
    late String publishedId;
    late String controlAppId;
    final appName = 'Home Inventory';
    const controlAppName = 'Supply Closet';
    const controlIcon = 'grid';

    await tester.runAsync(() async {
      final modules = await live.getJson(
        live.owner,
        '/api/v1/household/modules',
      );
      final tables = (modules['items'] as List)
          .cast<Map<String, dynamic>>()
          .where((module) => module['id'] == 'tables')
          .toList();
      expect(
        tables,
        isNotEmpty,
        reason: 'run the disposable server with STUBE_LIVE_TABLES=1',
      );
      expect(
        tables.single['enabled'],
        isTrue,
        reason: 'run the disposable server with STUBE_LIVE_TABLES=1',
      );
      expect(tables.single['surface'], containsPair('dynamic_apps', true));
      final ownerScopes = (live.owner['hub'] as Map)['scope'] as String;
      expect(
        ownerScopes.split(' '),
        containsAll(<String>['tables:read', 'tables:write']),
        reason: 'run the disposable server with STUBE_LIVE_TABLES=1',
      );

      // One original table and row, shared with the second member as editor.
      final table = await live.sendJson(
        live.owner,
        'POST',
        '/api/tables/v1/tables',
        body: {'title': 'Inventory'},
      );
      tableId = table['id'] as String;
      var revision = table['revision'] as int;

      final withName = await live.sendJson(
        live.owner,
        'POST',
        '/api/tables/v1/tables/$tableId/fields',
        body: {'name': 'Name', 'kind': 'text'},
        ifMatch: '"$revision"',
      );
      revision = withName['revision'] as int;
      nameField = ((withName['fields'] as List).last as Map)['id'] as String;

      final withLocation = await live.sendJson(
        live.owner,
        'POST',
        '/api/tables/v1/tables/$tableId/fields',
        body: {'name': 'Location', 'kind': 'text'},
        ifMatch: '"$revision"',
      );
      revision = withLocation['revision'] as int;
      locationField =
          ((withLocation['fields'] as List).last as Map)['id'] as String;

      final row = await live.sendJson(
        live.owner,
        'POST',
        '/api/tables/v1/tables/$tableId/rows',
        body: {
          'cells': {
            nameField: {'kind': 'text', 'value': 'Drill'},
            locationField: {'kind': 'text', 'value': 'Garage'},
          },
        },
      );
      rowId = row['id'] as String;
      final shared = await live.sendJson(
        live.owner,
        'PUT',
        '/api/tables/v1/tables/$tableId/members/${live.accountId(other)}',
        body: {'role': 'editor'},
        ifMatch: '"$revision"',
      );
      expect(shared['revision'], isA<int>());

      // The owner publishes through the real built web interface.
      await _runWeb(root, path, 'publish', [tableId, appName]);
      final listed = await live.getJson(live.owner, '/api/tables/v1/apps');
      final entries = (listed['items'] as List).cast<Map<String, dynamic>>();
      expect(entries, hasLength(1));
      expect(entries.single['name'], appName);
      publishedId = entries.single['id'] as String;
      final detail = await live.getJson(
        live.owner,
        '/api/tables/v1/apps/${_localApp(publishedId)}',
      );
      expect(detail['table_id'], tableId);
      expect(detail['name'], appName);

      // The editor discovers the same app through REST and MCP without a new grant.
      final editorList = await live.getJson(other, '/api/tables/v1/apps');
      expect(editorList['items'], [
        {'id': publishedId, 'name': appName, 'icon': entries.single['icon']},
      ]);
      expect(await live.mcp(other, 'tables_list_apps', {}), editorList);
    });

    // The editor opens the published app in Hub's real launcher and edits the row.
    final phone = (await tester.runAsync(Phone.create))!;
    addTearDown(phone.dispose);
    final hubClient = _ObservingHubClient(live.client);
    final signed = await _adopt(tester, live, other, phone);
    await _openHub(
      tester,
      session: signed.session,
      sessions: signed.sessions,
      client: hubClient,
    );
    final homeTile = find.byKey(ValueKey('home-tile-$publishedId'));
    await settleOrFail(
      tester,
      done: () => homeTile.evaluate().isNotEmpty,
      what: 'editor launcher entry for the published inventory',
      timeout: const Duration(seconds: 45),
    );
    await tester.ensureVisible(homeTile);
    await tester.tap(homeTile);
    await settleOrFail(
      tester,
      done: () => find.text('Drill').evaluate().isNotEmpty,
      what: 'editor published inventory grid',
      timeout: const Duration(seconds: 45),
    );
    expect(barOffers('Publish as app'), isFalse);
    expect(barOffers('Remove app'), isFalse);
    await tester.tap(find.text('Drill'));
    await settleOrFail(
      tester,
      done: () =>
          find.widgetWithText(TextField, 'Location').evaluate().isNotEmpty,
      what: 'editor row dialog',
      timeout: const Duration(seconds: 45),
    );
    await tester.enterText(find.widgetWithText(TextField, 'Location'), 'Shed');
    await tester.tap(find.text('Save').last);
    await settleOrFail(
      tester,
      done: () =>
          find.textContaining('Location: Shed').evaluate().isNotEmpty &&
          find.byType(TextField).evaluate().isEmpty,
      what: 'saved editor row',
      timeout: const Duration(seconds: 45),
    );

    // The original row shows the same value on web, REST and MCP.
    await tester.runAsync(() async {
      final ownerRow = await live.getJson(
        live.owner,
        '/api/tables/v1/tables/$tableId/rows/$rowId',
      );
      final editorRow = await live.getJson(
        other,
        '/api/tables/v1/tables/$tableId/rows/$rowId',
      );
      expect(_textCell(ownerRow, locationField), 'Shed');
      expect(_textCell(ownerRow, nameField), 'Drill');
      expect(ownerRow['id'], rowId);
      expect(editorRow, ownerRow);
      final mcpRow = await live.mcp(other, 'tables_get_row', {
        'id': tableId,
        'row': rowId,
      });
      expect(mcpRow, ownerRow);
      await _runWeb(root, path, 'verify-row', [tableId, 'Drill', 'Shed']);
    });

    // The editor is refused removing the publication, even after confirming.
    await tester.runAsync(() async {
      await live.expectMcpProblem(
        other,
        'tables_unpublish_app',
        {'id': _localApp(publishedId), 'idempotency_key': _uuid4()},
        403,
        'urn:stube:problem:forbidden',
      );
    });

    // Revoking the editor removes access while the Hub grid is open.
    await tester.runAsync(() async {
      final table = await live.getJson(
        live.owner,
        '/api/tables/v1/tables/$tableId',
      );
      await live.sendJson(
        live.owner,
        'DELETE',
        '/api/tables/v1/tables/$tableId/members/${live.accountId(other)}',
        ifMatch: '"${table['revision']}"',
      );
    });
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
    await settleOrFail(
      tester,
      done: () =>
          find.text('Drill').evaluate().isEmpty &&
          find.textContaining('Shed').evaluate().isEmpty &&
          find.byType(StubeProblemView).evaluate().isNotEmpty,
      what: 'Hub clearing the revoked published grid',
      timeout: const Duration(seconds: 45),
    );
    expect(
      find.textContaining(RegExp('not.?found', caseSensitive: false)),
      findsWidgets,
    );
    expect(find.byType(TextField), findsNothing);
    expect(find.byType(Dialog), findsNothing);

    // A second table and publication created through REST must reach Hub,
    // proving the launcher applies the post-revocation response.
    await tester.runAsync(() async {
      final controlTable = await live.sendJson(
        other,
        'POST',
        '/api/tables/v1/tables',
        body: {'title': 'Supplies'},
      );
      final controlTableId = controlTable['id'] as String;
      final published = await live.sendJson(
        other,
        'POST',
        '/api/tables/v1/apps',
        body: {
          'table_id': controlTableId,
          'name': controlAppName,
          'icon': controlIcon,
        },
      );
      controlAppId = published['id'] as String;
      expect(controlAppId, isNot(publishedId));
      expect(published['table_id'], controlTableId);
      expect(published['name'], controlAppName);
      expect(published['icon'], controlIcon);
      final listed = await live.getJson(other, '/api/tables/v1/apps');
      expect((listed['items'] as List).cast<Map<String, dynamic>>(), [
        {'id': controlAppId, 'name': controlAppName, 'icon': controlIcon},
      ]);
    });

    final controlTile = find.byKey(ValueKey('home-tile-$controlAppId'));
    final homeRequestMark = hubClient.requestCount;
    await tester.tap(_destination('Home'));
    await settleOrFail(
      tester,
      done: () {
        final afterHome = hubClient.appsCalls.where(
          (call) => call.sequence > homeRequestMark,
        );
        return afterHome.isNotEmpty && afterHome.every((call) => call.complete);
      },
      what: 'Hub launcher refreshing apps for Home',
      timeout: const Duration(seconds: 45),
    );
    final afterHome = hubClient.appsCalls
        .where((call) => call.sequence > homeRequestMark)
        .toList();
    expect(afterHome, isNotEmpty, reason: 'returning Home refreshes apps');
    for (final call in afterHome) {
      expect(call.statusCode, 200, reason: 'Hub apps refresh must succeed');
      final body = jsonDecode(call.body!) as Map<String, dynamic>;
      expect((body['items'] as List).cast<Map<String, dynamic>>(), [
        {'id': controlAppId, 'name': controlAppName, 'icon': controlIcon},
      ]);
    }
    await tester.pump();
    await settleOrFail(
      tester,
      done: () =>
          homeTile.evaluate().isEmpty && controlTile.evaluate().isNotEmpty,
      what: 'Hub launcher dropping the revoked app and showing the new app',
      timeout: const Duration(seconds: 45),
    );
    expect(homeTile, findsNothing);
    expect(controlTile, findsOneWidget);
    expect(find.text(appName), findsNothing);
    expect(find.text(controlAppName), findsWidgets);
    expect(find.text('Tables'), findsWidgets);

    await tester.runAsync(() async {
      final app = await live.request(
        other,
        'GET',
        '/api/tables/v1/apps/${_localApp(publishedId)}',
      );
      expect(app.statusCode, 404);
      expect(
        (jsonDecode(app.body) as Map<String, dynamic>)['type'],
        'urn:stube:problem:not-found',
      );
      final table = await live.request(
        other,
        'GET',
        '/api/tables/v1/tables/$tableId',
      );
      expect(table.statusCode, 404);
      final editorApps = await live.getJson(other, '/api/tables/v1/apps');
      final editorItems = (editorApps['items'] as List)
          .cast<Map<String, dynamic>>();
      expect(editorItems, [
        {'id': controlAppId, 'name': controlAppName, 'icon': controlIcon},
      ]);
      final mcpLists = await live.mcp(other, 'tables_list_apps', {});
      expect(mcpLists, editorApps);
      final mcpItems = (mcpLists['items'] as List).cast<Map<String, dynamic>>();
      expect(mcpItems.single['id'], controlAppId);
      expect(mcpItems.single['id'], isNot(publishedId));
      await live.expectMcpProblem(
        other,
        'tables_unpublish_app',
        {'id': _localApp(publishedId), 'idempotency_key': _uuid4()},
        404,
        'urn:stube:problem:not-found',
      );
      final ownerApp = await live.getJson(
        live.owner,
        '/api/tables/v1/apps/${_localApp(publishedId)}',
      );
      expect(ownerApp['id'], publishedId);
      expect(ownerApp['table_id'], tableId);
      expect(ownerApp['name'], appName);
      final ownerList = await live.getJson(live.owner, '/api/tables/v1/apps');
      expect((ownerList['items'] as List).cast<Map<String, dynamic>>(), [
        {'id': publishedId, 'name': appName, 'icon': ownerApp['icon']},
      ]);
    });

    // The owner removes the publication through web, then republishes the same table.
    await tester.runAsync(() async {
      await _runWeb(root, path, 'remove', [tableId, appName]);
      final gone = await live.request(
        live.owner,
        'GET',
        '/api/tables/v1/apps/${_localApp(publishedId)}',
      );
      expect(gone.statusCode, 404);
      expect(
        (jsonDecode(gone.body) as Map<String, dynamic>)['type'],
        'urn:stube:problem:not-found',
      );
      final table = await live.getJson(
        live.owner,
        '/api/tables/v1/tables/$tableId',
      );
      expect(table['title'], 'Inventory');
      expect(
        _textCell(
          await live.getJson(
            live.owner,
            '/api/tables/v1/tables/$tableId/rows/$rowId',
          ),
          locationField,
        ),
        'Shed',
      );

      await _runWeb(root, path, 'publish', [tableId, appName]);
      final list = await live.getJson(live.owner, '/api/tables/v1/apps');
      final entries = (list['items'] as List).cast<Map<String, dynamic>>();
      expect(entries, hasLength(1));
      final replacement = entries.single['id'] as String;
      expect(replacement, isNot(publishedId));
      final detail = await live.getJson(
        live.owner,
        '/api/tables/v1/apps/${_localApp(replacement)}',
      );
      expect(detail['table_id'], tableId);
      expect(detail['name'], appName);

      final row = await live.getJson(
        live.owner,
        '/api/tables/v1/tables/$tableId/rows/$rowId',
      );
      expect(row['id'], rowId);
      expect(_textCell(row, nameField), 'Drill');
      expect(_textCell(row, locationField), 'Shed');
      expect(
        await live.mcp(live.owner, 'tables_get_row', {
          'id': tableId,
          'row': rowId,
        }),
        row,
      );
      expect(
        await live.mcp(live.owner, 'tables_list_apps', {}),
        await live.getJson(live.owner, '/api/tables/v1/apps'),
      );
      await _runWeb(root, path, 'verify-app-row', [
        replacement,
        'Drill',
        'Shed',
      ]);
      await _runWeb(root, path, 'verify-row', [tableId, 'Drill', 'Shed']);
    });
    expect(tester.takeException(), isNull);
  }, skip: livePath == null || !liveTables);
}

class _Live {
  _Live(this.origin, this.owner, this.other);

  factory _Live.open(Map<String, dynamic> raw) => _Live(
    raw['origin'] as String,
    raw,
    (raw['other'] as Map).cast<String, dynamic>(),
  );

  final String origin;
  final Map<String, dynamic> owner;
  final Map<String, dynamic> other;
  final http.Client client = http.Client();
  int _keys = 0;

  String token(Map<String, dynamic> person, String kind) =>
      (person[kind] as Map)['access_token'] as String;

  String accountId(Map<String, dynamic> person) =>
      (person['session'] as Map)['account_id'] as String;

  String _key() => jsonEncode('live-$pid-${++_keys}');

  Future<http.Response> request(
    Map<String, dynamic> person,
    String method,
    String path,
  ) async {
    final request = http.Request(method, Uri.parse('$origin$path'));
    request.headers['accept'] = 'application/json';
    request.headers['authorization'] = 'Bearer ${token(person, 'hub')}';
    if (method != 'GET' && method != 'HEAD') {
      request.headers['idempotency-key'] = _key();
    }
    return http.Response.fromStream(await client.send(request));
  }

  Future<Map<String, dynamic>> getJson(
    Map<String, dynamic> person,
    String path,
  ) => sendJson(person, 'GET', path);

  Future<Map<String, dynamic>> sendJson(
    Map<String, dynamic> person,
    String method,
    String path, {
    Object? body,
    String? ifMatch,
  }) async {
    final request = http.Request(method, Uri.parse('$origin$path'));
    request.headers['accept'] = 'application/json';
    request.headers['authorization'] = 'Bearer ${token(person, 'hub')}';
    if (method != 'GET' && method != 'HEAD') {
      request.headers['idempotency-key'] = _key();
    }
    if (ifMatch != null) request.headers['if-match'] = ifMatch;
    if (body != null) {
      request.headers['content-type'] = 'application/json';
      request.body = jsonEncode(body);
    }
    final response = await http.Response.fromStream(await client.send(request));
    final text = response.body;
    expect(
      response.statusCode,
      200,
      reason: '$method $path failed with HTTP ${response.statusCode}',
    );
    return jsonDecode(text) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> _call(
    Map<String, dynamic> person,
    String name,
    Map<String, Object?> arguments, {
    Map<String, Object?> extra = const {},
  }) async {
    final response = await client.post(
      Uri.parse('$origin/mcp'),
      headers: {
        'authorization': 'Bearer ${token(person, 'agent')}',
        'content-type': 'application/json',
        'accept': 'application/json, text/event-stream',
        'mcp-protocol-version': '2026-07-28',
        'mcp-method': 'tools/call',
        'mcp-name': name,
      },
      body: jsonEncode({
        'jsonrpc': '2.0',
        'id': 1,
        'method': 'tools/call',
        'params': {
          'arguments': arguments,
          'name': name,
          ...extra,
          '_meta': {
            'io.modelcontextprotocol/protocolVersion': '2026-07-28',
            'io.modelcontextprotocol/clientCapabilities': {
              'elicitation': {'form': <String, Object?>{}},
            },
          },
        },
      }),
    );
    final text = response.body;
    final data = text.startsWith('{')
        ? text
        : RegExp(
                r'^data: ?(\{.*)$',
                multiLine: true,
              ).firstMatch(text)?.group(1) ??
              '{}';
    final document = jsonDecode(data) as Map<String, dynamic>;
    final result = document['result'] as Map<String, dynamic>?;
    expect(result, isNotNull, reason: '$name returned no MCP result');
    return result!;
  }

  Future<Map<String, dynamic>> _confirmedCall(
    Map<String, dynamic> person,
    String name,
    Map<String, Object?> arguments,
  ) async {
    final first = await _call(person, name, arguments);
    expect(
      first['resultType'],
      'input_required',
      reason: '$name must ask for confirmation first',
    );
    final requestState = first['requestState'];
    expect(
      requestState,
      isA<String>(),
      reason: '$name confirmation must carry request state',
    );
    expect(
      requestState as String,
      isNotEmpty,
      reason: '$name confirmation request state must not be empty',
    );
    return _call(
      person,
      name,
      arguments,
      extra: {
        'requestState': requestState,
        'inputResponses': {
          'confirm': {
            'action': 'accept',
            'content': {'confirm': true},
          },
        },
      },
    );
  }

  Future<Map<String, dynamic>> mcp(
    Map<String, dynamic> person,
    String name,
    Map<String, Object?> arguments,
  ) async {
    final result = await _call(person, name, arguments);
    expect(
      result['isError'] ?? false,
      isFalse,
      reason: '$name returned an MCP error',
    );
    return (result['structuredContent'] as Map).cast<String, dynamic>();
  }

  Future<Map<String, dynamic>> expectMcpProblem(
    Map<String, dynamic> person,
    String name,
    Map<String, Object?> arguments,
    int status,
    String type,
  ) async {
    final result = await _confirmedCall(person, name, arguments);
    expect(
      result['resultType'],
      isNot('input_required'),
      reason: '$name asked for confirmation again after accepting',
    );
    expect(result['isError'], isTrue, reason: '$name must fail');
    final problem = (((result['_meta'] as Map?)?['dev.stube/problem']) as Map?)
        ?.cast<String, dynamic>();
    expect(problem, isNotNull, reason: '$name must return a problem');
    expect(
      problem,
      containsPair('status', status),
      reason: '$name problem status must be $status',
    );
    expect(
      problem,
      containsPair('type', type),
      reason: '$name problem type must be $type',
    );
    return problem!;
  }

  void close() => client.close();
}

class _ObservedAppsCall {
  _ObservedAppsCall(this.sequence);

  final int sequence;
  int? statusCode;
  String? body;

  bool get complete => body != null;
}

/// Observes Hub's real `GET /api/tables/v1/apps` responses without changing them.
class _ObservingHubClient extends http.BaseClient {
  _ObservingHubClient(this._inner);

  final http.Client _inner;
  final appsCalls = <_ObservedAppsCall>[];
  int _started = 0;

  int get requestCount => _started;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final sequence = ++_started;
    final observed =
        request.method == 'GET' && request.url.path == '/api/tables/v1/apps'
        ? _ObservedAppsCall(sequence)
        : null;
    if (observed != null) appsCalls.add(observed);
    final response = await _inner.send(request);
    if (observed == null) return response;
    observed.statusCode = response.statusCode;
    return http.StreamedResponse(
      _tee(response.stream, observed),
      response.statusCode,
      contentLength: response.contentLength,
      request: request,
      headers: response.headers,
      isRedirect: response.isRedirect,
      persistentConnection: response.persistentConnection,
      reasonPhrase: response.reasonPhrase,
    );
  }
}

Stream<List<int>> _tee(http.ByteStream source, _ObservedAppsCall call) async* {
  final bytes = <int>[];
  await for (final chunk in source) {
    bytes.addAll(chunk);
    yield chunk;
  }
  call.body = utf8.decode(bytes);
}

String _localApp(String globalId) => globalId.split(':').last;

String _uuid4() {
  final random = Random.secure();
  final bytes = List<int>.generate(16, (_) => random.nextInt(256));
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  final hex = bytes
      .map((byte) => byte.toRadixString(16).padLeft(2, '0'))
      .join();
  return '${hex.substring(0, 8)}-${hex.substring(8, 12)}-'
      '${hex.substring(12, 16)}-${hex.substring(16, 20)}-${hex.substring(20)}';
}

String _textCell(Map<String, dynamic> row, String field) {
  final cell = (row['cells'] as Map)[field] as Map;
  expect(cell['kind'], 'text');
  return cell['value'] as String;
}

Directory _repoRoot() {
  var directory = Directory.current.absolute;
  while (!File('${directory.path}/scripts/live-server.py').existsSync()) {
    final parent = directory.parent;
    if (parent.path == directory.path) {
      fail('run from the repository');
    }
    directory = parent;
  }
  return directory;
}

Future<void> _runWeb(
  Directory root,
  String livePath,
  String command,
  List<String> args,
) async {
  final result = await Process.run('node', [
    '${root.path}/clients/apps/general/test/support/household_apps_web.mjs',
    command,
    livePath,
    ...args,
  ], workingDirectory: root.path);
  if (result.exitCode != 0) {
    fail(
      'web command $command failed (${result.exitCode}):\n'
      '${result.stdout}\n${result.stderr}',
    );
  }
}

Future<({AccountSessions sessions, AccountSession session})> _adopt(
  WidgetTester tester,
  _Live live,
  Map<String, dynamic> person,
  Phone phone,
) async {
  final origin = Uri.parse(live.origin);
  final documents = await tester.runAsync(() async {
    final discovery = await live.client.get(
      origin.resolve('/.well-known/stube'),
    );
    expect(discovery.statusCode, 200);
    final openid = await live.client.get(
      origin.resolve('/.well-known/openid-configuration'),
    );
    expect(openid.statusCode, 200);
    return (
      ServerInfo.fromJson(jsonDecode(discovery.body) as Map<String, dynamic>),
      OpenIdMetadata.validated(
        jsonDecode(openid.body) as Map<String, dynamic>,
        expectedIssuer: origin,
      ),
    );
  });
  final info = documents!.$1;
  final metadata = documents.$2;
  final server = Server(origin: origin, info: info, metadata: metadata);
  final hub = (person['hub'] as Map).cast<String, dynamic>();
  final session = (person['session'] as Map).cast<String, dynamic>();
  final expiresIn = hub['expires_in'] as int? ?? 3600;
  final signed = SignInSucceeded(
    tokens: TokenSet(
      accessToken: hub['access_token'] as String,
      refreshToken: hub['refresh_token'] as String,
      expiresAt: DateTime.now().add(Duration(seconds: expiresIn)),
      scopes: (hub['scope'] as String).split(' '),
    ),
    account: SignedInAccount(
      subject: session['account_id'] as String,
      sessionId: '',
      name: session['display_name'] as String?,
      household: session['household_id'] as String?,
    ),
  );
  return (await tester.runAsync(() async {
    await phone.accounts.create(recursive: true);
    final sessions = AccountSessions(
      base: phone.accounts,
      secrets: phone.secrets,
      hooks: const AccountSignOutHooks.none(),
      httpClient: live.client,
    );
    final result = await sessions.adopt(server, signed);
    expect(result, isA<SessionAdopted>(), reason: 'adopt the live Hub session');
    return (sessions: sessions, session: (result as SessionAdopted).session);
  }))!;
}

Future<void> _openHub(
  WidgetTester tester, {
  required AccountSession session,
  required AccountSessions sessions,
  required http.Client client,
}) async {
  tester.view.physicalSize = const Size(390, 844);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: StubeTheme.light(),
      builder: (context, child) =>
          StubeLanguageScope(language: StubeLanguage.english, child: child!),
      home: ModuleShell(
        session: session,
        sessions: sessions,
        httpClient: client,
        webSession: WebSessionCleanup(FakeCookieStore()),
        nativeModules: hubNativeModules,
        openInBrowser: (url) => fail('unexpected browser handoff: $url'),
        onSignInAgain: () => fail('unexpected sign-in request'),
        onSignedOut: (_, _) => fail('unexpected sign-out'),
      ),
    ),
  );
  await settleOrFail(
    tester,
    done: () => find.byType(StubeScaffold).evaluate().isNotEmpty,
    what: 'signed-in Hub shell',
    timeout: const Duration(seconds: 45),
  );
}

Finder _destination(String label) {
  final bar = find.descendant(
    of: find.byType(NavigationBar),
    matching: find.text(label),
  );
  if (bar.evaluate().isNotEmpty) return bar.first;
  final rail = find.descendant(
    of: find.byType(NavigationRail),
    matching: find.text(label),
  );
  expect(rail, findsOneWidget, reason: 'destination $label');
  return rail.first;
}
