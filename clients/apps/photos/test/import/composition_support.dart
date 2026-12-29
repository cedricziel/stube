import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_composition.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/server_pace.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:stube_core/stube_core.dart';

import '../support/app_fixture.dart' show FakeSecrets;
import 'albums_adapter_support.dart' show AlbumWire, albumGlobal;
import 'cancel_support.dart';
import 'files_wire_support.dart';
import 'library_wire_support.dart';
import 'links_wire_support.dart';
import 'real_upload_support.dart';
import 'share_intake_support.dart';
import 'support.dart';

/// The token the session sends, and the one a refresh hands out. Neither may
/// appear in anything the app reports.
const compToken = 'comp-token-4711';
const compRefreshed = 'comp-fresh-9021';
const compRefreshToken = 'comp-refresh-5530';

/// One request as it reached the transport: no token, only whether one was sent.
typedef Req = ({
  String method,
  String path,
  bool auth,
  String? key,
  String via,
});

/// A synthetic server for the whole import: the Files, links, library and
/// upload fakes the adapters are tested against, behind one transport that
/// logs every request at the lowest seam.
final class CompositionWire extends http.BaseClient {
  CompositionWire() {
    folder = files.addFolder('Shared to Stube');
    links.addFolder('Shared to Stube');
  }

  final files = FilesWire();
  final links = LinksWire();
  final library = LibraryWire();
  final upload = MiniUploadServer();
  final albums = AlbumWire(() => true);

  /// The landing folder both Files fakes know.
  late final String folder;

  final List<Req> log = [];

  /// The JSON bodies of the create-file requests, in order.
  final List<Map<String, Object?>> fileBodies = [];

  String _via = 'direct';

  /// A client that is this transport and says which of the app's two transports
  /// (`http` for requests and `upload` for chunks) a request came through.
  http.Client via(String name) => _Via(this, name);

  /// Runs when a request is dispatched, before it is routed.
  void Function(Req request)? onDispatch;

  /// Answers a request instead of the servers; `nth` counts the requests of
  /// that method and path before this one.
  http.Response? Function(Req request, int nth)? reply;

  /// Aborts the server has been told of.
  int get deletes => log.where((r) => r.method == 'DELETE').length;

  List<Req> where(String method, [String? path]) => [
    for (final r in log)
      if (r.method == method && (path == null || r.path.contains(path))) r,
  ];

  /// Awaited once a request is dispatched, before the servers see it (a test
  /// moves the session or the generation there, mid-step).
  Future<void> Function(Req request)? beforeRoute;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    // The app asks once for the account's language; it is no part of an import.
    if (request.url.path == '/api/v1/me/session') {
      return http.StreamedResponse(const Stream.empty(), 404);
    }
    final r = (
      method: request.method,
      path: request.url.path,
      auth: request.headers.containsKey('authorization'),
      key: request.headers['idempotency-key'],
      via: _via,
    );
    log.add(r);
    if (r.method == 'POST' &&
        r.path == '${FilesWire.api}/files' &&
        request is http.Request) {
      fileBodies.add(jsonDecode(request.body) as Map<String, Object?>);
    }
    onDispatch?.call(r);
    await beforeRoute?.call(r);
    final answer = reply?.call(r, where(r.method, r.path).length - 1);
    if (answer != null) {
      return http.StreamedResponse(
        Stream.value(answer.bodyBytes),
        answer.statusCode,
        headers: answer.headers,
      );
    }
    final p = r.path;
    if (p == LibraryWire.lookupPath) return library.client.send(request);
    if (r.method == 'DELETE') {
      return http.StreamedResponse(const Stream.empty(), 204);
    }
    if (p == LibraryWire.checkPath || p.startsWith('/api/v1/uploads')) {
      return upload.client.send(request);
    }
    if (p.startsWith('/api/photos/v1/albums')) {
      return albums.client.send(request);
    }
    if (r.method == 'POST' && p == '${FilesWire.api}/files' ||
        p.endsWith('/children')) {
      links.claims.addAll(upload.present);
      // A linked file is an asset of the library the lookup then finds.
      for (final h in upload.present) {
        library.library[h] = assetN(library.library.length + 1);
      }
      return links.client.send(request);
    }
    return files.client.send(request);
  }
}

/// What the app reads of the session now, as a test moves it.
final class Stamp {
  Stamp(this.value);

  ImportSessionStamp value;

  ImportSessionStamp call() => value;

  ImportSessionStamp copy({
    String? household,
    int? tokenGeneration,
    int? aclEpoch,
    AccountScope? scope,
  }) => ImportSessionStamp(
    scope: scope ?? value.scope,
    household: household ?? value.household,
    tokenGeneration: tokenGeneration ?? value.tokenGeneration,
    aclEpoch: aclEpoch ?? value.aclEpoch,
  );
}

/// A signed-in session of account `ada`, whose refresh endpoint is [refresh].
Future<(AccountSession, Directory)> compSession(
  Future<http.Response> Function(http.Request) refresh, {
  String originText = 'https://home.example',
  String accountId = 'ada',
  String token = compToken,
  Duration lockTimeout = const Duration(seconds: 40),
  Duration expiresIn = const Duration(hours: 1),
  Map<String, ModuleInfo> modules = const {},
}) async {
  final dir = await Directory.systemTemp.createTemp('composition');
  final origin = Uri.parse(originText);
  final tokens = TokenManager.forAccount(
    secrets: FakeSecrets(),
    accountId: accountId,
    server: origin,
    tokenEndpoint: origin.resolve('/token'),
    clientId: 'stube-app-photos',
    lockDirectory: dir,
    httpClient: MockClient(refresh),
    lockTimeout: lockTimeout,
  );
  await tokens.adopt(
    TokenSet(
      accessToken: token,
      refreshToken: compRefreshToken,
      expiresAt: DateTime.now().add(expiresIn),
      scopes: const ['openid'],
    ),
    SignedInAccount(subject: accountId, sessionId: 'session-1'),
    server: origin,
  );
  final session = AccountSession(
    record: AccountRecord(
      server: origin,
      accountId: accountId,
      household: 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008',
    ),
    server: Server(
      origin: origin,
      info: ServerInfo(name: 'Home', version: '1', modules: modules),
    ),
    tokens: tokens,
  );
  return (session, dir);
}

/// The import composed over [wire] for one session, with the share ready.
final class Composed {
  Composed._(this.rig, this.wire, this.stamp, this.session, this._dir)
    : started = stamp.value;

  static Future<Composed> open({
    Future<http.Response> Function(http.Request)? refresh,
    VirtualClock? clock,
  }) async {
    final rig = await Rig.open();
    final (session, dir) = await compSession(
      refresh ??
          (request) async => http.Response(
            jsonEncode({
              'access_token': compRefreshed,
              'refresh_token': 'comp-rotated',
              'expires_in': 3600,
            }),
            200,
          ),
    );
    final c = Composed._(
      rig,
      CompositionWire(),
      Stamp(
        ImportSessionStamp(
          scope: rig.queue.scope,
          household: 'h1',
          tokenGeneration: 1,
          aclEpoch: 1,
        ),
      ),
      session,
      dir,
    );
    c.bridge
      ..items = 1
      ..declared[0] = 40;
    await rig.queue.recordLandingFolder(
      owner: ada,
      householdId: 'h1',
      folderId: c.wire.folder,
      name: 'Shared to Stube',
      now: DateTime.now().toUtc(),
    );
    c.clock = clock;
    // The share is confirmed on the clock the import runs on: the real one unless a test moves its own.
    rig.stagingWorld.now = clock?.call() ?? DateTime.now().toUtc();
    c.composition = c.compose(session);
    c.engine.progress.listen(c.events.add);
    return c;
  }

  /// The composition for [session] over the fake transport.
  ImportComposition compose(AccountSession session) {
    final time = clock;
    return ImportComposition(
      session: session,
      queue: rig.queue,
      area: rig.area,
      durable: Directory('${rig.stagingWorld.root.path}/account-durable'),
      read: reader.call,
      bridge: bridge,
      httpClient: wire.via('http'),
      uploadClient: wire.via('upload'),
      stamp: stamp.call,
      sessionEnded: ended.future,
      onAuthenticationFailure: (_) async => authFailures++,
      watchEvery: const Duration(milliseconds: 10),
      newBatchId: () => 'b1',
      now: time?.call,
      pace: time == null ? null : ServerPace(now: time.call, sleep: time.sleep),
    );
  }

  /// The time the import runs on, when a test moves it itself.
  VirtualClock? clock;

  final Rig rig;
  final CompositionWire wire;
  final Stamp stamp;
  final AccountSession session;
  final Directory _dir;
  final bridge = FakeBridge();
  final reader = Reader();
  final events = <Object>[];
  final ended = Completer<void>();
  int authFailures = 0;
  late final ImportComposition composition;

  final ImportSessionStamp started;

  ForegroundImport get engine => composition.engine;

  /// Stages the share the platform holds and hands it to the engine.
  Future<Submission> share() async {
    final staged = await composition.intake.stage(bridge.active!, h1, 1);
    return engine.submit((staged as Staged).share);
  }

  /// Confirms the staged share for [albumGlobal] (acknowledged) and runs it.
  Future<void> shareToAlbum() async {
    final staged = await composition.intake.stage(bridge.active!, h1, 1);
    await composition.intake.confirm((staged as Staged).share);
    await rig.queue.chooseAlbum('b1', albumId: albumGlobal, role: 'owner');
    await rig.queue.acknowledgeAudience(
      'b1',
      albumId: albumGlobal,
      role: 'owner',
      shared: false,
      now: rig.stagingWorld.now,
    );
    await engine.resumePending();
  }

  /// Ends the session the way the owner does once its teardown is over.
  void endSession() => ended.complete();

  Future<List<ImportItemRow>> rows() => rig.queue.items('b1');

  Future<void> dispose() async {
    await bridge.dispose();
    await rig.dispose();
    rig.stagingWorld.dispose();
    await _dir.delete(recursive: true);
  }
}

final class _Via extends http.BaseClient {
  _Via(this._wire, this._name);

  final CompositionWire _wire;
  final String _name;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    _wire._via = _name;
    return _wire.send(request);
  }
}

/// Time that only moves when something waits on it: a wait of minutes costs nothing, and the
/// server's own bucket reads the same clock.
final class VirtualClock {
  /// Starts at [start].
  VirtualClock([DateTime? start])
    : _now = start ?? DateTime.utc(2026, 4, 1, 12);

  DateTime _now;

  /// Runs when something starts to wait (a test acts in the middle of a wait).
  void Function()? onSleep;

  /// How long was waited in all.
  Duration waited = Duration.zero;

  /// The time now.
  DateTime call() => _now;

  /// Waits [d]: the clock moves on and the event loop gets a turn.
  Future<void> sleep(Duration d) async {
    onSleep?.call();
    _now = _now.add(d);
    waited += d;
    await Future<void>.delayed(Duration.zero);
  }
}
