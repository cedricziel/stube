import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:math';

import 'package:ffi/ffi.dart';
import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/hashing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_core/upload.dart';

part 'conflict.dart';
part 'create.dart';
part 'linux.dart';
part 'pair.dart';
part 'publish.dart';
part 'tree.dart';

/// The original household no longer has a usable session.
final class SignedOut implements Exception {}

/// Attaches credentials only while the original household is active.
final class BoundClient extends http.BaseClient {
  /// Wraps the transport shared by the Files and blob clients.
  BoundClient(this._http, this._current, this._household);

  /// Keep the watcher alive when the access token expires without a network.
  factory BoundClient.forManager(
    http.Client transport,
    TokenManager manager,
    String household,
  ) => BoundClient(transport, () async {
    final token = await manager.accessTokenFor();
    if (token == null &&
        manager.lastRefreshFailure == RefreshFailure.unreachable) {
      throw http.ClientException('Offline');
    }
    return (token, manager.household);
  }, household);
  final http.Client _http;
  final Future<(String?, String?)> Function() _current;
  final String _household;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final (token, household) = await _current();
    if (token == null || household != _household) throw SignedOut();
    request.followRedirects = false;
    request.headers['Authorization'] = 'Bearer $token';
    return _http.send(request);
  }
}

/// RFC 8252 callback bound only on the local interface.
class LoopbackBrowser extends OAuthApp implements BrowserAuthenticator {
  /// Capture the port before consuming the single callback.
  LoopbackBrowser(this._listener, String id)
    : redirectUri = Uri.http('127.0.0.1:${_listener.port}', '/cb'),
      super(callbackPath: '/cb', modules: const ['files'], clientId: id);
  final HttpServer _listener;

  @override
  final Uri redirectUri;

  @override
  Future<Uri?> authenticate(Uri authorizationUrl) async {
    await Process.start('xdg-open', [
      authorizationUrl.toString(),
    ], mode: ProcessStartMode.detached);
    return callback();
  }

  /// Receives the browser redirect.
  Future<Uri?> callback() async {
    await for (final request in _listener) {
      final uri = request.requestedUri;
      final valid =
          request.method == 'GET' &&
          uri.path == callbackPath &&
          uri.origin == redirectUri.origin;
      request.response.statusCode = valid ? 200 : 400;
      request.response.write('Return to the Stube terminal.');
      await request.response.close();
      if (valid) return uri;
    }
    return null;
  }
}

class _Memory implements SecretStore {
  String? _token;
  @override
  Future<String?> read(String key) async => _token;
  @override
  Future<void> write(String key, String value) async {
    _token = value;
  }

  @override
  Future<void> delete(String key) async {
    _token = null;
  }
}

Future<void> _login(
  String address,
  http.Client transport,
  Directory locks,
  List<String> args,
) async {
  final registry = ServerRegistry.release(httpClient: transport);
  final added = await registry.add(address);
  if (added is! ServerAdded) throw SignedOut();
  final server = added.server;
  final listener = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
  final SignInResult result;
  final LoopbackBrowser browser;
  try {
    final cache = File('${locks.path}/clients.json');
    final registrations = cache.existsSync()
        ? jsonDecode(cache.readAsStringSync()) as Map<String, dynamic>
        : <String, dynamic>{};
    final origin = server.origin.toString();
    final fresh = !registrations.containsKey(origin);
    if (fresh) {
      final request =
          http.Request('POST', server.origin.resolve('/oauth/register'))
            ..followRedirects = false
            ..headers['Content-Type'] = 'application/json'
            ..body = jsonEncode({
              'client_name': 'Stube Linux',
              'redirect_uris': ['http://127.0.0.1:${listener.port}/cb'],
              'token_endpoint_auth_method': 'none',
              'grant_types': ['authorization_code', 'refresh_token'],
            });
      final response = await http.Response.fromStream(
        await transport.send(request),
      );
      if (response.statusCode != 201) throw SignedOut();
      final body = jsonDecode(response.body) as Map<String, dynamic>;
      registrations[origin] = body['client_id'] as String;
    }
    browser = LoopbackBrowser(listener, registrations[origin] as String);
    result = await OAuthClient(
      server: server,
      app: browser,
      browser: browser,
      httpClient: transport,
    ).signIn().timeout(const Duration(minutes: 5));
    if (fresh && result is SignInSucceeded) {
      final temp = File('${cache.path}.tmp')
        ..writeAsStringSync(jsonEncode(registrations), flush: true);
      temp.renameSync(cache.path);
    }
  } finally {
    await listener.close(force: true);
  }
  if (result is! SignInSucceeded) throw SignedOut();
  final household = result.account.household;
  if (household == null || household.isEmpty) throw SignedOut();
  final manager = TokenManager.forAccount(
    server: server.origin,
    accountId: result.account.subject,
    secrets: _Memory(),
    tokenEndpoint: server.metadata!.tokenEndpoint,
    clientId: browser.clientId,
    lockDirectory: locks,
    httpClient: transport,
  );
  await manager.recoverLock();
  await manager.adopt(result.tokens, result.account, server: server.origin);
  final bound = BoundClient.forManager(transport, manager, household);
  final client = StubeClient(baseUrl: server.origin, httpClient: bound);
  final pair = Pair(locks, client, [
    server.origin.toString(),
    result.account.subject,
    household,
  ]);
  if (args.length == 2) {
    final both = args[1] == 'both';
    stdout.writeln(
      both
          ? 'Send all eligible local documents and folders, including existing unpaired files, and receive all Files documents? Copies remain after disconnect. Type include to confirm.'
          : 'Receive new documents and subfolders, and send edits to those documents? Copies remain after disconnect. Type include to confirm.',
    );
    if (stdin.readLineSync() != 'include') return;
    if (both) {
      pair.includeAdditions();
    } else {
      pair.includeTree();
    }
  }
  if (args.length == 3) {
    final name = args.last;
    if (args[1] == 'compare') {
      final copy = await pair.compare(name);
      stdout.writeln(
        'Files draft saved at ${jsonEncode(copy.path)}. Edit your local copy, then run publish with the same name.',
      );
    } else {
      final status = await pair.confirm(name);
      stdout.writeln(status ?? 'Verified');
    }
    return;
  }
  if (pair.folder != null) {
    pair.status();
    await _watch(pair);
    return;
  }
  final folders = await choices(client);
  stdout.writeln('Home folders available for offline use');
  for (final (index, folder) in folders.indexed) {
    stdout.writeln('${index + 1}. ${jsonEncode(folder.name)}');
  }
  if (folders.isEmpty) return;
  stdout.writeln(
    'Local copies remain after disconnect or loss of access. Only existing documents up to 16 MiB. Subfolders, external storage, hidden and ambiguous names excluded. Enter a folder number to confirm.',
  );
  final selection = int.tryParse(stdin.readLineSync() ?? '');
  if (selection == null || selection < 1 || selection > folders.length) return;
  await pair.start(folders[selection - 1].id);
  await _watch(pair);
}

Future<void> _watch(Pair pair) async {
  stdout.writeln(
    'Checking every 30 seconds. Ctrl+C stops. Run again with disconnect to forget this folder.',
  );
  while (true) {
    await watchOnce(pair);
    await Future<void>.delayed(const Duration(seconds: 30));
  }
}

/// One watcher pass. Retry temporary failures while retaining the pairing.
Future<void> watchOnce(Pair pair) async {
  try {
    await pair.check();
  } on http.ClientException {
    stdout.writeln('Offline. Edits pending. Will retry.');
  } on SocketException {
    stdout.writeln('Offline. Edits pending. Will retry.');
  } on StubeProblem catch (e) {
    if (e.status < 500 && e.status != 408 && e.status != 429) {
      stdout.writeln('Access or folder changed. Stopped. Local drafts remain.');
      rethrow;
    }
    stdout.writeln('Server unavailable. Will retry.');
  }
}

/// Direct children only. Read every page before displaying the choices.
Future<List<FilesNode>> choices(StubeClient client) async {
  final files = FilesBackupClient(client);
  final home = await files.homeRoot();
  return (await children(
    files,
    home,
  )).where((item) => item.kind == 'folder' && item.managed).toList();
}

/// Fetches a complete listing, refusing misplaced nodes or repeated cursors.
Future<List<FilesNode>> children(FilesBackupClient files, String parent) async {
  final items = <FilesNode>[];
  final seen = <String>{};
  String? cursor;
  do {
    final page = await files.listChildren(parent, cursor: cursor);
    for (final item in page.items) {
      if (item.parent != parent) throw const FilesAnswerMalformed('parent');
      items.add(item);
    }
    cursor = page.nextCursor;
    if (cursor != null && !seen.add(cursor)) {
      throw const FilesAnswerMalformed('cursor');
    }
  } while (cursor != null);
  return items;
}

/// Starts a foreground Linux session.
Future<void> main(List<String> args) async {
  if (!Platform.isLinux ||
      !(args.length == 1 ||
          args.length == 2 && ['tree', 'both'].contains(args[1]) ||
          args.length == 3 && ['compare', 'publish'].contains(args[1]))) {
    stderr.writeln('On Linux run dart run bin/stube.dart https://your-server');
    exitCode = 64;
    return;
  }
  final locks = Directory('${Platform.environment['HOME']!}/.stube-linux');
  if (!locks.existsSync()) {
    Process.runSync('/usr/bin/mkdir', ['-m', '700', '--', locks.path]);
  }
  _directory(locks);
  if (locks.statSync().mode & 63 != 0) {
    throw StateError('Private folder required');
  }
  final file = File('${locks.path}/lock');
  await LockFile.recover(file);
  final lock = await LockFile.acquire(file, timeout: Duration.zero);
  final transport = http.Client();
  try {
    if (args.first == 'disconnect') {
      _disconnect(locks);
      return;
    }
    if (args.first == 'reset-login') {
      final cache = File('${locks.path}/clients.json');
      if (cache.existsSync()) cache.deleteSync();
      stdout.writeln(
        'Browser registrations reset. Run again with the server address.',
      );
      return;
    }
    await _login(args.first, transport, locks, args);
  } on StateError catch (e) {
    stderr.writeln(e.message);
    exitCode = 1;
  } catch (_) {
    stderr.writeln(
      'Stopped. Check the HTTPS address, connection and Files access, then sign in again. For a rebuilt server run with reset-login.',
    );
    exitCode = 1;
  } finally {
    transport.close();
    await lock.release();
  }
}

void _directory(Directory dir) {
  if (FileSystemEntity.typeSync(dir.path, followLinks: false) !=
      FileSystemEntityType.directory) {
    throw StateError('Folder missing or linked');
  }
}
