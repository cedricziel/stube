import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/import/album_adder.dart';
import 'package:photos/import/albums_adapter.dart';
import 'package:photos/import/import_queue.dart';
import 'package:stube_core/stube_core.dart';

import '../support/app_fixture.dart' show FakeSecrets;
import 'album_support.dart';
import 'planner_support.dart';
import 'support.dart';

/// The token every request of the session carries.
const albumToken = 'album-token-4711';

/// Text that must never leave the adapter in an error.
const albumSecret = 'album-secret-9f2c';

const albumUuid = '01a26f42-61de-7532-a567-24ef9be60001';
const albumGlobal = 'stube:photos:album:$albumUuid';
const otherAlbumGlobal =
    'stube:photos:album:01a26f42-61de-7532-a567-24ef9be60002';

/// The global id of asset number [n].
String assetOf(int n) =>
    'stube:photos:asset:01a26f42-61de-7532-a567-${n.toString().padLeft(12, '0')}';

/// An album as the server lists it.
Map<String, Object?> albumJson(
  String id, {
  String title = 'Holiday',
  String role = 'owner',
  Object? shared = false,
}) => {
  'id': id,
  'title': title,
  'description': '',
  'count': 3,
  'cover': null,
  'role': role,
  'shared': shared,
  'updated_at': '2026-04-01T12:00:00Z',
};

http.Response jsonOf(Object? body, [int status = 200]) => http.Response(
  jsonEncode(body),
  status,
  headers: {'content-type': 'application/json'},
);

http.Response problemOf(
  int status,
  String type, {
  Map<String, String> headers = const {},
}) => http.Response(
  jsonEncode({
    'type': type,
    'title': albumSecret,
    'status': status,
    'detail': albumSecret,
  }),
  status,
  headers: {'content-type': 'application/problem+json', ...headers},
);

/// One request as the transport saw it.
typedef AlbumRequest = ({
  String method,
  Uri url,
  Map<String, String> headers,
  List<int> body,
  bool followRedirects,
});

/// A synthetic Photos server for the album routes, shaped as the server answers
/// them (`stube-photos` `albums_rest.rs`): the album list by cursor, and the add
/// with the stored answer of every idempotency key (replayed for the same body,
/// `422 idempotency-key-reused` for another).
final class AlbumWire {
  AlbumWire(this._isCurrent);

  final bool Function() _isCurrent;

  /// The pages of the list by the cursor that asked for them (null: the first).
  Map<String?, Object?> pages = {
    null: {
      'items': [albumJson(albumGlobal)],
      'next_cursor': null,
    },
  };

  /// Every request that reached the transport, counted as it is called.
  final List<AlbumRequest> seen = [];

  /// What `isCurrent` said at each dispatch.
  final List<bool> currentAtDispatch = [];

  /// The abort trigger each request carried.
  final List<Future<void>?> triggers = [];

  /// Replaces the answer of a request; `nth` counts requests of that method.
  http.Response? Function(AlbumRequest request, int nth)? answer;

  /// A transport fault for the request that follows this many: the add is
  /// carried out and stored, and its answer is lost.
  bool loseNextAnswer = false;

  /// Runs once a request is recorded, before it is answered.
  FutureOr<void> Function(AlbumRequest request, int nth)? onRequest;

  final Map<String, ({String body, http.Response response})> _stored = {};
  final Map<String, int> _count = {};

  /// The assets the server holds in the album.
  final Set<String> members = {};

  late final http.Client client = MockClient.streaming((request, body) async {
    final bytes = await body.toBytes();
    seen.add((
      method: request.method,
      url: request.url,
      headers: {...request.headers},
      body: bytes,
      followRedirects: request.followRedirects,
    ));
    currentAtDispatch.add(_isCurrent());
    triggers.add(request is http.Abortable ? request.abortTrigger : null);
    final r = seen.last;
    final nth = _count.update(r.method, (n) => n + 1, ifAbsent: () => 0);
    await onRequest?.call(r, nth);
    final response = answer?.call(r, nth) ?? _serve(r);
    if (loseNextAnswer && r.method == 'POST') {
      loseNextAnswer = false;
      throw http.ClientException('lost $albumSecret');
    }
    return http.StreamedResponse(
      Stream.value(response.bodyBytes),
      response.statusCode,
      headers: response.headers,
      request: request,
    );
  });

  http.Response _serve(AlbumRequest r) {
    if (r.method == 'GET') {
      final cursor = r.url.queryParameters['cursor'];
      final page = pages[cursor];
      return page == null
          ? problemOf(400, 'urn:stube:problem:validation')
          : jsonOf(page);
    }
    final key = r.headers['idempotency-key'] ?? '';
    final text = utf8.decode(r.body);
    final earlier = _stored[key];
    if (earlier != null) {
      return earlier.body == '${r.url.path} $text'
          ? earlier.response
          : problemOf(422, 'urn:stube:problem:idempotency-key-reused');
    }
    final assets = ((jsonDecode(text) as Map)['assets'] as List).cast<String>();
    final fresh = [
      for (final a in assets)
        if (members.add(a)) a,
    ];
    final response = jsonOf({
      'added': fresh,
      'skipped': [
        for (final a in assets)
          if (!fresh.contains(a)) {'id': a, 'reason': 'already-present'},
      ],
    });
    _stored[key] = (body: '${r.url.path} $text', response: response);
    return response;
  }
}

/// A queue, a fake Photos server, the real adapter and the real `AlbumAdder`.
final class AlbumWorld {
  AlbumWorld._(this.queue, this.session, this._dir, this._refresh) {
    wire = AlbumWire(() => current);
    adder = _adderOf(albums());
  }

  /// A batch `b1` of account `ada` whose album is [albumGlobal], confirmed as
  /// an owner's own, unshared album.
  static Future<AlbumWorld> open({
    String token = albumToken,
    bool album = true,
  }) async {
    final queue = await openQueue(newKey: countingKeys());
    await batch(queue);
    if (album) {
      await queue.changeAlbum('b1', albumId: albumGlobal, albumRole: 'owner');
      await queue.acknowledgeAudience(
        'b1',
        albumId: albumGlobal,
        role: 'owner',
        shared: false,
        now: t0,
      );
    }
    final dir = await Directory.systemTemp.createTemp('album-world');
    final refreshBox = <http.Response Function()?>[null];
    final origin = Uri.parse('https://home.example');
    final tokens = TokenManager.forAccount(
      secrets: FakeSecrets(),
      accountId: 'ada',
      server: origin,
      tokenEndpoint: origin.resolve('/token'),
      clientId: 'stube-app-photos',
      lockDirectory: dir,
      httpClient: MockClient(
        (_) async => refreshBox.single?.call() ?? http.Response('{}', 500),
      ),
    );
    await tokens.adopt(
      TokenSet(
        accessToken: token,
        refreshToken: 'refresh-token',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      const SignedInAccount(subject: 'ada', sessionId: 'session-1'),
      server: origin,
    );
    final session = AccountSession(
      record: AccountRecord(
        server: origin,
        accountId: 'ada',
        household: 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008',
      ),
      server: Server(
        origin: origin,
        info: ServerInfo(name: 'Home', version: '1', modules: const {}),
      ),
      tokens: tokens,
    );
    return AlbumWorld._(queue, session, dir, refreshBox);
  }

  final List<http.Response Function()?> _refresh;

  /// The answer of the token endpoint (default: a failure).
  set refresh(http.Response Function()? answer) => _refresh[0] = answer;

  final ImportQueue queue;
  final AccountSession session;
  final Directory _dir;
  late final AlbumWire wire;
  late AlbumAdder adder;

  /// The asset lookup of the add step.
  final FakeAlbums library = FakeAlbums();

  /// What `isCurrent` answers.
  bool current = true;

  /// How often `isCurrent` was asked.
  int asked = 0;

  /// When set, `isCurrent` turns false from its n-th question on (from 1).
  int? staleFromAsk;

  /// How often the session reported that it no longer holds.
  int authenticationFailures = 0;

  /// The run's cancellation, when a test makes one.
  Completer<void>? cancel;

  DateTime clock = DateTime.utc(2026, 4, 1, 12);

  /// Runs on the n-th question of `isCurrent` (from 1), before it is answered.
  void Function(int ask)? onAsk;

  bool _isCurrent() {
    asked++;
    onAsk?.call(asked);
    if (staleFromAsk != null && asked >= staleFromAsk!) current = false;
    return current;
  }

  SdkAlbums albums({
    Duration timeout = const Duration(hours: 1),
    http.Client? over,
    Future<void>? cancelled,
  }) => SdkAlbums.forSession(
    session,
    httpClient: over ?? wire.client,
    isCurrent: _isCurrent,
    onAuthenticationFailure: (_) async => authenticationFailures++,
    cancel: cancelled ?? cancel?.future,
    timeout: timeout,
  );

  AlbumAdder _adderOf(AlbumAdds adds) => AlbumAdder(
    queue: queue,
    library: library,
    albums: adds,
    now: () => clock,
    jitter: () => 1,
  );

  /// A real `AlbumAdder` over [adds].
  AlbumAdder adderOver(AlbumAdds adds) => adder = _adderOf(adds);

  /// A linked item `i1` waiting for its asset, which the library now holds.
  Future<void> linked({String id = 'i1', int n = 1}) async {
    final hash = blake3Of(bytesOf(90 + n));
    await queue.addItem(
      id: id,
      batchId: 'b1',
      part: 'single',
      stagedName: '$id.bin',
      displayName: 'IMG_$id.jpg',
      mediaType: 'image/jpeg',
      size: 64,
    );
    await queue.recordHash(id, blake3: hash, size: 64);
    await queue.decide(
      id,
      ifCreateKey: (await queue.item(id))!.createKey,
      state: 'linking',
    );
    await queue.recordLinked(
      id,
      identity: await queue.identity(id),
      fileId: 'stube:files:file:$id',
    );
    library.library[hash] = assetOf(n);
  }

  Future<ImportItemRow> row([String id = 'i1']) async =>
      (await queue.item(id))!;

  Future<void> close() async {
    await queue.close();
    await _dir.delete(recursive: true);
  }
}
