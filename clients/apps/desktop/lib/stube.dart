import 'dart:async';
import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:math';

import 'package:ffi/ffi.dart';
import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart' show StubeClient, StubeProblem;
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_core/upload.dart';

export 'package:stube_core/desktop_folder.dart'
    show choices, children, digest, safeName;

part 'conflict.dart';
part 'create.dart';
part 'linux.dart';
part 'pair.dart';
part 'publish.dart';
part 'tree.dart';

/// The original household no longer has a usable session.
final class SignedOut implements Exception {}

String _full(Object? scope) => switch (scope) {
  'account' =>
    'Your storage is full. Delete files for good or ask a household admin '
        'for more space.',
  'household' =>
    "This household's storage is full. Ask a household admin for more space.",
  'instance' => 'The server is out of space. Ask whoever runs it to make room.',
  _ => 'There is no space left for this upload. Ask a household admin.',
};

/// What to say when [error] is a lack of space, else null.
String? spaceWords(Object error) => error is StubeProblem && error.status == 507
    ? _full(error.extensions['scope'])
    : null;

/// Whether a failed pass may succeed on the next scheduled check.
///
/// Access denials, account or household changes, replaced local folders,
/// corrupt drafts and certificate verification failures stay terminal.
bool transientSyncFailure(Object error) {
  if (error is StubeProblem) {
    return error.status >= 500 || error.status == 408 || error.status == 429;
  }
  if (error is TlsException) {
    return !_certificateFailure(error);
  }
  return error is http.ClientException ||
      error is SocketException ||
      error is TimeoutException;
}

bool _certificateFailure(TlsException error) {
  if (error is CertificateException) return true;
  final details = '${error.message} ${error.osError ?? ''}'.toUpperCase();
  return details.contains('CERTIFICATE');
}

StubeProblem? _terminalDenial(int status) {
  const problems = <int, (String, String)>{
    401: ('unauthenticated', 'Authentication required'),
    403: ('forbidden', 'Forbidden'),
    404: ('not-found', 'Not found'),
  };
  final problem = problems[status];
  return problem == null
      ? null
      : StubeProblem(
          type: 'urn:stube:problem:${problem.$1}',
          title: problem.$2,
          status: status,
        );
}

final class _AbortableRequestCopy extends http.BaseRequest with http.Abortable {
  _AbortableRequestCopy(
    super.method,
    super.url,
    this._inner,
    this.abortTrigger,
  ) {
    contentLength = _inner.contentLength;
    followRedirects = _inner.followRedirects;
    maxRedirects = _inner.maxRedirects;
    persistentConnection = _inner.persistentConnection;
    headers.addAll(_inner.headers);
  }

  final http.BaseRequest _inner;
  @override
  final Future<void>? abortTrigger;

  @override
  http.ByteStream finalize() {
    super.finalize();
    return _inner.finalize();
  }
}

Stream<List<int>> _stalledBody(
  Stream<List<int>> source,
  Duration stall,
  void Function() onTimeout,
  Object timeoutError,
) {
  late final StreamController<List<int>> controller;
  StreamSubscription<List<int>>? subscription;
  Timer? timer;
  var done = false;
  void stop() {
    timer?.cancel();
    timer = null;
  }

  void arm() {
    stop();
    if (done) return;
    timer = Timer(stall, () {
      if (done) return;
      done = true;
      stop();
      controller.onCancel = null;
      onTimeout();
      if (!controller.isClosed) {
        controller
          ..addError(timeoutError)
          ..close();
      }
      unawaited(subscription?.cancel());
    });
  }

  controller = StreamController<List<int>>(
    sync: true,
    onListen: () {
      subscription = source.listen(
        (chunk) {
          if (done) return;
          arm();
          controller.add(chunk);
        },
        onError: (Object error, StackTrace stack) {
          if (done) return;
          controller.addError(error, stack);
        },
        onDone: () {
          if (done) return;
          done = true;
          stop();
          controller.onCancel = null;
          if (!controller.isClosed) controller.close();
        },
      );
      arm();
    },
    onPause: () {
      stop();
      subscription?.pause();
    },
    onResume: () {
      subscription?.resume();
      arm();
    },
    onCancel: () {
      if (done) return null;
      done = true;
      stop();
      return subscription?.cancel();
    },
  );
  return controller.stream;
}

/// Attaches credentials only while the original household is active.
final class BoundClient extends http.BaseClient {
  /// Wraps the transport shared by the Files and blob clients.
  BoundClient(
    this._http,
    this._current,
    this._household, {
    this.stall = const Duration(seconds: 60),
  });

  /// Keep the watcher alive when the access token expires without a network.
  factory BoundClient.forManager(
    http.Client transport,
    TokenManager manager,
    String household, {
    DateTime Function()? wallClock,
    Duration Function()? monotonicClock,
  }) {
    final wall = wallClock ?? DateTime.now;
    final stopwatch = Stopwatch()..start();
    final monotonic = monotonicClock ?? () => stopwatch.elapsed;
    // A 30 s token timeout leaves 5 s to start inside the server's 60 s grace.
    const retryLimit = Duration(seconds: 35);
    var signedOut = false;
    var hadFailureSinceToken = manager.lastRefreshFailure != null;
    Future<String?>? inFlight;

    bool withinRetryLimit(Duration elapsed) =>
        elapsed >= Duration.zero && elapsed < retryLimit;

    Future<String?> lookup() async {
      if (signedOut) throw SignedOut();
      final startedMonotonic = monotonic();
      final startedWall = wall();
      String? token;
      try {
        token = await manager.accessTokenFor();
      } on Object {
        hadFailureSinceToken = true;
        rethrow;
      }
      if (token != null) {
        if (manager.household != household) {
          signedOut = true;
          throw SignedOut();
        }
        hadFailureSinceToken = false;
        return token;
      }
      final failure = manager.lastRefreshFailure;
      if (failure == RefreshFailure.unreachable) {
        hadFailureSinceToken = true;
        throw http.ClientException('Offline');
      }
      if (failure != RefreshFailure.timedOut) {
        hadFailureSinceToken = true;
        return null;
      }
      if (hadFailureSinceToken ||
          manager.household != household ||
          !withinRetryLimit(monotonic() - startedMonotonic) ||
          !withinRetryLimit(wall().difference(startedWall))) {
        signedOut = true;
        throw SignedOut();
      }
      hadFailureSinceToken = true;
      try {
        final retried = await manager.accessTokenFor();
        if (retried == null || manager.household != household) {
          signedOut = true;
          throw SignedOut();
        }
        hadFailureSinceToken = false;
        return retried;
      } on SignedOut {
        signedOut = true;
        rethrow;
      } on Object {
        signedOut = true;
        throw SignedOut();
      }
    }

    Future<(String?, String?)> current() async {
      if (signedOut) throw SignedOut();
      var active = inFlight;
      if (active == null) {
        late final Future<String?> pending;
        pending = lookup().whenComplete(() {
          if (identical(inFlight, pending)) inFlight = null;
        });
        inFlight = pending;
        active = pending;
      }
      return (await active, household);
    }

    return BoundClient(transport, current, household);
  }
  final http.Client _http;
  final Future<(String?, String?)> Function() _current;
  final String _household;

  /// How long a non-upload request may make no progress before aborting.
  final Duration stall;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final trigger = request is http.Abortable ? request.abortTrigger : null;
    var aborted = false;
    if (trigger != null) {
      unawaited(
        trigger.then(
          (_) => aborted = true,
          onError: (Object _, StackTrace _) => aborted = true,
        ),
      );
    }
    final (token, household) = await _current();
    if (token == null || household != _household) throw SignedOut();
    if (aborted) throw http.RequestAbortedException(request.url);
    request.followRedirects = false;
    request.headers['Authorization'] = 'Bearer $token';
    if (trigger != null) {
      return _http.send(request);
    }
    final abort = Completer<void>();
    final copy = _AbortableRequestCopy(
      request.method,
      request.url,
      request,
      abort.future,
    );
    final response = await _http
        .send(copy)
        .timeout(
          stall,
          onTimeout: () {
            if (!abort.isCompleted) abort.complete();
            throw http.RequestAbortedException(request.url);
          },
        );
    final denial = _terminalDenial(response.statusCode);
    final body = _stalledBody(response.stream, stall, () {
      if (!abort.isCompleted) abort.complete();
    }, denial ?? http.RequestAbortedException(request.url));
    return http.StreamedResponse(
      body,
      response.statusCode,
      contentLength: response.contentLength,
      request: response.request,
      headers: response.headers,
      isRedirect: response.isRedirect,
      persistentConnection: response.persistentConnection,
      reasonPhrase: response.reasonPhrase,
    );
  }
}

/// RFC 8252 callback bound only on the local interface.
class LoopbackBrowser extends OAuthApp implements BrowserAuthenticator {
  /// Capture the port before consuming the single callback.
  LoopbackBrowser(this._listener, String id)
    : super(
        redirect: 'http://127.0.0.1:${_listener.port}/cb',
        modules: const ['files'],
        clientId: id,
      );
  final HttpServer _listener;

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
          uri.path == redirectUri.path &&
          uri.origin == redirectUri.origin;
      request.response.statusCode = valid ? 200 : 400;
      request.response.write('Return to Stube Files.');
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

/// Authenticate using system browser PKCE and resume only the same household.
Future<Pair> signIn(
  String address,
  http.Client transport,
  Directory locks, {
  void Function(String)? progress,
}) async {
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
  return Pair(locks, client, [
    server.origin.toString(),
    result.account.subject,
    household,
  ], progress: progress);
}

void _directory(Directory dir) {
  if (FileSystemEntity.typeSync(dir.path, followLinks: false) !=
      FileSystemEntityType.directory) {
    throw StateError('Folder missing or linked');
  }
}

/// Hold one private journal exclusively for the session.
Future<(Directory, LockFile)> lockHome() async {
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
  return (locks, lock);
}
