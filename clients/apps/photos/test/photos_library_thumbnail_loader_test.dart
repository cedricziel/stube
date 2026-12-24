import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';

/// A 1x1 PNG, decodable by the engine.
final _png = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

/// Another 1x1 PNG, so a second account's image differs from the first's.
final _otherPng = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYPj/HwADAgH/'
  '5ncLrgAAAABJRU5ErkJggg==',
);

PhotosTimelineBucketItem _item(int n, {String thumbV = 'v1'}) =>
    PhotosTimelineBucketItem(
      archived: false,
      favourite: false,
      hasMotion: false,
      id:
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-'
          '${n.toString().padLeft(12, '0')}',
      kind: 'image',
      takenLocal: '2026-01-01T00:00:00',
      thumbV: thumbV,
    );

/// One request that reached the fake transport.
class _Call {
  _Call(this.request, this._world) {
    body = StreamController<List<int>>(
      onCancel: () {
        cancelled = true;
        final gate = cancelGate;
        if (gate == null) {
          _close();
          return null;
        }
        return gate.future.whenComplete(_close);
      },
    );
    unawaited(body.done.then((_) => _close()));
  }

  final http.BaseRequest request;
  final _World _world;
  final response = Completer<http.StreamedResponse>();
  late final StreamController<List<int>> body;
  Completer<void>? cancelGate;
  var cancelled = false;
  var aborted = false;
  var _isOpen = true;

  String get version => request.url.queryParameters['v']!;

  void _close() {
    if (!_isOpen) return;
    _isOpen = false;
    _world.open--;
  }

  void headers([int status = 200]) =>
      response.complete(http.StreamedResponse(body.stream, status));

  void send(List<int> bytes) => body.add(bytes);

  Future<void> finish() => body.close();

  /// Answers with a whole problem document and closes the body.
  void problem(
    int status,
    String type, {
    Map<String, String> headers = const {},
  }) {
    body.add(
      utf8.encode(jsonEncode({'type': type, 'title': 't', 'status': status})),
    );
    unawaited(body.close());
    response.complete(
      http.StreamedResponse(
        body.stream,
        status,
        headers: {'content-type': 'application/problem+json', ...headers},
      ),
    );
  }

  /// Answers with a complete thumbnail.
  Future<void> succeed([List<int> bytes = const [1, 2, 3]]) async {
    headers();
    send(bytes);
    await finish();
  }
}

class _Transport extends http.BaseClient {
  _Transport(this._world);

  final _World _world;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    final call = _Call(request, _world);
    _world.calls.add(call);
    _world.open++;
    if (_world.open > _world.maxOpen) _world.maxOpen = _world.open;
    if (_world.honourAbort && request is http.Abortable) {
      unawaited(
        request.abortTrigger!.whenComplete(() {
          if (call.response.isCompleted) return;
          call.aborted = true;
          call.response.completeError(
            http.RequestAbortedException(request.url),
          );
          call._close();
        }),
      );
    }
    return call.response.future;
  }
}

class _Store implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

/// A real `PhotosLibraryClient` over a fake transport, and a loader on it.
class _World {
  final calls = <_Call>[];
  var open = 0;
  var maxOpen = 0;
  var honourAbort = true;
  var generation = 0;
  var refreshes = 0;
  var reauthentications = 0;
  var visible = true;
  var notifications = 0;
  var now = DateTime.utc(2026, 1, 1);
  late final PhotosLibraryClient client;
  late final PhotosLibraryThumbnailLoader loader;

  static Future<_World> create({
    int maxInFlight = 6,
    Duration? retryAfterCap,
    Duration? automaticReloadLimit = const Duration(minutes: 1),
  }) async {
    final world = _World();
    final temp = await Directory.systemTemp.createTemp('thumbnail-loader');
    addTearDown(() => temp.delete(recursive: true));
    final origin = Uri.parse('https://photos.example.test');
    final server = Server(
      origin: origin,
      info: ServerInfo(name: 'Photos', version: '1', modules: const {}),
    );
    final tokenClient = MockClient2((request) async {
      world.refreshes++;
      return http.Response(
        jsonEncode({
          'access_token': 'refreshed-access',
          'refresh_token': 'rotated-refresh',
          'expires_in': 3600,
        }),
        200,
        headers: {'content-type': 'application/json'},
      );
    });
    final tokens = TokenManager.forAccount(
      secrets: _Store(),
      accountId: 'stube:identity:account:photos',
      server: origin,
      tokenEndpoint: Uri.parse('https://photos.example.test/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      httpClient: tokenClient,
      clock: () => DateTime(2026, 1, 1),
      leeway: Duration.zero,
    );
    await tokens.adopt(
      TokenSet(
        accessToken: 'active-token',
        refreshToken: 'refresh-token',
        expiresAt: DateTime(2026, 1, 1).add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      const SignedInAccount(
        subject: 'stube:identity:account:photos',
        sessionId: 'session-1',
      ),
      server: origin,
    );
    final session = AccountSession(
      record: AccountRecord(
        server: origin,
        accountId: 'stube:identity:account:photos',
      ),
      server: server,
      tokens: tokens,
    );
    world.client = PhotosLibraryClient(
      session: session,
      httpClient: _Transport(world),
      isCurrent: () => true,
      refreshGeneration: () => world.generation,
      onReauthenticationRequired: (_) async => world.reauthentications++,
    );
    world.loader = PhotosLibraryThumbnailLoader(
      accountKey: 'account-a',
      fetch: world.fetch,
      maxInFlight: maxInFlight,
      retryAfterCap: retryAfterCap,
      automaticReloadLimit: automaticReloadLimit,
      now: () => world.now,
    )..addListener(() => world.notifications++);
    addTearDown(world.dispose);
    return world;
  }

  Future<Stream<List<int>>> fetch({
    required String assetId,
    required String thumbV,
    required ThumbnailTransfer transfer,
    required bool Function() canSendRequest,
  }) => client.getAssetThumbnail(
    assetId: assetId,
    thumbV: thumbV,
    transfer: transfer,
    canSendRequest: () => visible && canSendRequest(),
  );

  /// A new refresh generation: what the app does on a session change.
  void newGeneration({String accountKey = 'account-a'}) {
    generation++;
    loader.reset(accountKey: accountKey, fetch: fetch);
  }

  Future<void> settle() => pumpEventQueue();

  var _disposed = false;

  void dispose() {
    if (_disposed) return;
    _disposed = true;
    loader.dispose();
  }
}

/// A one-function `http.Client` for the token endpoint.
class MockClient2 extends http.BaseClient {
  MockClient2(this._handler);

  final Future<http.Response> Function(http.Request) _handler;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final response = await _handler(request as http.Request);
    return http.StreamedResponse(
      Stream.value(response.bodyBytes),
      response.statusCode,
    );
  }
}

Uint8List _bytesOf(ImageProvider? image) => (image! as MemoryImage).bytes;

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('keeps_bytes_for_at_most_600_tiles', () async {
    final w = await _World.create();

    Future<void> load(int n) async {
      w.loader.demand(_item(n));
      await w.settle();
      await w.calls.last.succeed();
      await w.settle();
    }

    // The first tile stays on screen, every later one scrolls past.
    await load(0);
    for (var n = 1; n <= 600; n++) {
      await load(n);
      w.loader.release(_item(n));
    }

    expect(w.loader.imageFor(_item(0)), isNotNull);
    expect(w.loader.imageFor(_item(1)), isNull);
    expect(w.loader.imageFor(_item(2)), isNotNull);
    expect(w.loader.imageFor(_item(600)), isNotNull);

    // A tile shown again counts as fresh, so the next one drops another.
    w.loader
      ..demand(_item(2))
      ..release(_item(2));
    await load(601);
    expect(w.loader.imageFor(_item(2)), isNotNull);
    expect(w.loader.imageFor(_item(3)), isNull);

    // A dropped tile is asked for again when it returns.
    final asked = w.calls.length;
    w.loader.demand(_item(1));
    await w.settle();
    expect(w.calls, hasLength(asked + 1));
  });

  test('thumbnail_demand_dedups_by_account_asset_and_thumb_version', () async {
    final w = await _World.create();
    final a = _item(1);

    w.loader
      ..demand(a)
      ..demand(a);
    await w.settle();
    expect(w.calls, hasLength(1));

    await w.calls[0].succeed();
    await w.settle();
    expect(_bytesOf(w.loader.imageFor(a)), [1, 2, 3]);
    w.loader.demand(a);
    await w.settle();
    expect(w.calls, hasLength(1));

    final newer = _item(1, thumbV: 'v2');
    w.loader.demand(newer);
    await w.settle();
    expect(w.calls, hasLength(2));
    expect(w.calls[1].version, 'v2');
    expect(w.loader.imageFor(a), isNull);
    expect(w.loader.imageFor(newer), isNull);
    await w.calls[1].succeed([9]);
    await w.settle();
    expect(_bytesOf(w.loader.imageFor(newer)), [9]);
    expect(w.loader.imageFor(a), isNull);

    w.newGeneration(accountKey: 'account-b');
    w.loader.demand(newer);
    await w.settle();
    expect(w.calls, hasLength(3));
  });

  test('photos_library_never_exceeds_six_thumbnail_requests', () async {
    final w = await _World.create();
    for (var i = 0; i < 10; i++) {
      w.loader.demand(_item(i));
    }
    await w.settle();
    expect(w.calls, hasLength(6));
    expect(w.loader.inFlight, 6);

    w.calls[0].cancelGate = Completer<void>();
    w.calls[0].headers();
    w.calls[0].send([1]);
    await w.settle();
    w.loader.evict(_item(0).id);
    await w.settle();
    expect(w.calls[0].cancelled, isTrue);
    expect(w.loader.inFlight, 6);
    expect(w.calls, hasLength(6), reason: 'a draining source holds its slot');

    w.calls[0].cancelGate!.complete();
    await w.settle();
    expect(w.calls, hasLength(7));

    for (var i = 1; i < w.calls.length; i++) {
      await w.calls[i].succeed();
      await w.settle();
    }
    expect(w.calls, hasLength(10));
    expect(w.maxOpen, 6);
    expect(w.loader.inFlight, 0);
  });

  test(
    'thumbnail_stale_headers_with_a_held_body_cancel_keep_the_slot',
    () async {
      final w = await _World.create()
        ..honourAbort = false;
      for (var i = 0; i < 6; i++) {
        w.loader.demand(_item(i));
      }
      await w.settle();
      w.newGeneration();
      w.loader.demand(_item(100));
      await w.settle();
      expect(w.calls, hasLength(6), reason: 'old requests still hold the cap');

      w.calls[0].cancelGate = Completer<void>();
      w.calls[0].headers();
      await w.settle();
      expect(w.calls[0].cancelled, isTrue, reason: 'stale body is cancelled');
      expect(w.calls, hasLength(6), reason: 'its cancel has not finished');

      w.calls[0].cancelGate!.complete();
      await w.settle();
      expect(w.calls, hasLength(7));
      expect(w.maxOpen, 6);
    },
  );

  test('thumbnail_reset_aborts_pending_requests_and_starts_new_ones', () async {
    final w = await _World.create();
    for (var i = 0; i < 6; i++) {
      w.loader.demand(_item(i));
    }
    await w.settle();

    w.newGeneration(accountKey: 'account-b');
    for (var i = 10; i < 16; i++) {
      w.loader.demand(_item(i));
    }
    await w.settle();

    expect(w.calls, hasLength(12));
    expect(w.calls.take(6).every((call) => call.aborted), isTrue);
    expect(w.maxOpen, 6);
    expect(w.notifications, 1, reason: 'only the reset itself notified');
  });

  test(
    'thumbnail_reset_with_a_transport_that_ignores_abort_holds_the_cap',
    () async {
      final w = await _World.create()
        ..honourAbort = false;
      for (var i = 0; i < 6; i++) {
        w.loader.demand(_item(i));
      }
      await w.settle();
      w.newGeneration(accountKey: 'account-b');
      w.loader.demand(_item(10));
      await w.settle();
      expect(w.calls, hasLength(6));

      // The old request answers late; its body is cancelled and its slot frees.
      w.calls[0].headers();
      await w.settle();
      expect(w.calls, hasLength(7));
      expect(w.maxOpen, 6);
      expect(w.loader.imageFor(_item(0)), isNull);
    },
  );

  test(
    'thumbnail_account_switch_frees_slots_as_abort_ignoring_sources_cancel',
    () async {
      final w = await _World.create()
        ..honourAbort = false;
      for (var i = 0; i < 6; i++) {
        w.loader.demand(_item(i));
      }
      await w.settle();
      for (final call in w.calls) {
        call.cancelGate = Completer<void>();
        call.headers();
        call.send([1]);
      }
      await w.settle();

      w.newGeneration(accountKey: 'account-b');
      for (var i = 10; i < 13; i++) {
        w.loader.demand(_item(i));
      }
      await w.settle();
      expect(w.calls.every((call) => call.cancelled), isTrue);
      expect(
        w.calls,
        hasLength(6),
        reason: 'every old source is still closing',
      );
      expect(w.loader.inFlight, 6);

      w.calls[0].cancelGate!.complete();
      w.calls[1].cancelGate!.complete();
      await w.settle();
      expect(w.calls, hasLength(8), reason: 'two slots freed, two new starts');

      for (final call in w.calls.take(6)) {
        if (!call.cancelGate!.isCompleted) call.cancelGate!.complete();
      }
      await w.settle();
      expect(w.calls, hasLength(9));
      expect(w.maxOpen, 6);
      for (final call in w.calls.skip(6)) {
        expect(call.request.url.queryParameters['v'], 'v1');
      }
      for (var i = 6; i < w.calls.length; i++) {
        await w.calls[i].succeed();
      }
      await w.settle();
      expect(w.loader.inFlight, 0);
      expect(_bytesOf(w.loader.imageFor(_item(10))), [1, 2, 3]);
    },
  );

  test('thumbnail_reset_discards_stale_generation_results', () async {
    final w = await _World.create()
      ..honourAbort = false;
    for (var i = 1; i <= 3; i++) {
      w.loader.demand(_item(i));
    }
    await w.settle();
    w.calls[1].headers();
    w.calls[1].send([7]);
    await w.settle();

    w.newGeneration();
    final afterReset = w.notifications;
    expect(w.calls[1].cancelled, isTrue);

    w.calls[0].headers();
    w.calls[2].problem(403, 'urn:stube:problem:forbidden');
    w.calls[1].send([8]);
    await w.settle();

    for (var i = 1; i <= 3; i++) {
      expect(w.loader.imageFor(_item(i)), isNull);
      expect(w.loader.failureFor(_item(i)), isNull);
    }
    expect(w.notifications, afterReset);
    expect(w.loader.inFlight, 0);
  });

  test('thumbnail_evict_cancels_and_ignores_late_completion', () async {
    final w = await _World.create();
    final a = _item(1);
    w.loader.demand(a);
    await w.settle();
    w.calls[0].headers();
    w.calls[0].send([1]);
    await w.settle();

    w.loader.evict(a.id);
    await w.settle();
    final afterEvict = w.notifications;
    expect(w.calls[0].cancelled, isTrue);
    w.calls[0].send([2]);
    await w.settle();
    expect(w.loader.imageFor(a), isNull);
    expect(w.notifications, afterEvict);
    expect(w.loader.inFlight, 0);
  });

  test('thumbnail_body_error_is_retryable_and_frees_the_slot', () async {
    final w = await _World.create();
    final a = _item(1);
    w.loader.demand(a);
    await w.settle();
    w.calls[0].headers();
    w.calls[0].send([1]);
    w.calls[0].body.addError(const SocketException('reset'));
    unawaited(w.calls[0].finish());
    await w.settle();

    final failure = w.loader.failureFor(a);
    expect(failure, isA<PhotosThumbnailRetryable>());
    expect(failure!.problem, isNull);
    expect(w.loader.inFlight, 0);
    expect(w.open, 0);
  });

  test(
    'thumbnail_failures_classify_removed_retryable_reauthenticate',
    () async {
      final cases = <(String, int, Type)>[
        ('urn:stube:problem:forbidden', 403, PhotosThumbnailRemoved),
        ('urn:stube:problem:not-found', 404, PhotosThumbnailRemoved),
        (
          'urn:stube:problem:derivative-unavailable',
          404,
          PhotosThumbnailRetryable,
        ),
        ('urn:stube:problem:rate-limited', 429, PhotosThumbnailRetryable),
        ('urn:stube:problem:unavailable', 503, PhotosThumbnailRetryable),
        ('urn:example:weird', 500, PhotosThumbnailRetryable),
        (
          'urn:stube:problem:unauthenticated',
          401,
          PhotosThumbnailReauthenticate,
        ),
      ];
      for (final (type, status, expected) in cases) {
        final w = await _World.create();
        final item = _item(1);
        w.loader.demand(item);
        await w.settle();
        w.calls[0].problem(status, type);
        await w.settle();
        if (status == 401) {
          // The SDK refreshes (real file locking) and replays once.
          for (var i = 0; i < 100 && w.calls.length < 2; i++) {
            await Future<void>.delayed(const Duration(milliseconds: 10));
          }
          expect(w.calls, hasLength(2));
          w.calls[1].problem(status, type);
          await w.settle();
        }
        final failure = w.loader.failureFor(item);
        expect(failure.runtimeType, expected, reason: type);
        expect(failure!.problem!.type, type);
        expect(w.loader.imageFor(item), isNull);
        expect(w.loader.inFlight, 0);
        final calls = w.calls.length;
        if (failure is! PhotosThumbnailRetryable) {
          w.loader
            ..demand(item)
            ..retry(item);
          await w.settle();
          expect(w.calls, hasLength(calls), reason: 'never re-fetched');
        }
      }
    },
  );

  test('thumbnail_transport_error_is_retryable', () async {
    final w = await _World.create();
    final a = _item(1);
    w.loader.demand(a);
    await w.settle();
    w.calls[0].response.completeError(const SocketException('offline'));
    w.calls[0]._close();
    await w.settle();

    expect(w.loader.failureFor(a), isA<PhotosThumbnailRetryable>());
    expect(w.loader.failureFor(a)!.problem, isNull);
    expect(w.loader.inFlight, 0);
  });

  test('thumbnail_retry_respects_retry_after', () async {
    final w = await _World.create(automaticReloadLimit: null);
    final item = _item(1);
    w.loader.demand(item);
    await w.settle();
    w.calls[0].problem(
      429,
      'urn:stube:problem:rate-limited',
      headers: {'retry-after': '30'},
    );
    await w.settle();
    final failure = w.loader.failureFor(item)! as PhotosThumbnailRetryable;
    expect(failure.retryAt, w.now.add(const Duration(seconds: 30)));

    w.loader
      ..demand(item)
      ..retry(item);
    await w.settle();
    expect(w.calls, hasLength(1));

    w.now = w.now.add(const Duration(seconds: 31));
    w.loader
      ..retry(item)
      ..retry(item);
    await w.settle();
    expect(w.calls, hasLength(2));
    expect(w.loader.failureFor(item), isNull);

    await w.calls[1].succeed();
    await w.settle();
    expect(_bytesOf(w.loader.imageFor(item)), [1, 2, 3]);
  });

  test('thumbnail_library_retry_after_longer_than_ten_minutes_stays_intact_by_default', () async {
    for (final seconds in [601, 3600, 86400]) {
      final w = await _World.create();
      final item = _item(1);
      w.loader.demand(item);
      await w.settle();
      w.calls[0].problem(
        429,
        'urn:stube:problem:rate-limited',
        headers: {'retry-after': '$seconds'},
      );
      await w.settle();
      final failure = w.loader.failureFor(item)! as PhotosThumbnailRetryable;
      expect(
        failure.retryAt,
        w.now.add(Duration(seconds: seconds)),
        reason: 'the Library is not capped ($seconds s)',
      );
    }
  });

  test(
    'thumbnail_search_retry_after_clamps_into_zero_through_ten_minutes',
    () async {
      const cases = <(int, Duration)>[
        (0, Duration.zero),
        (30, Duration(seconds: 30)),
        (600, Duration(minutes: 10)),
        (601, Duration(minutes: 10)),
        (86400, Duration(minutes: 10)),
      ];
      for (final (seconds, expected) in cases) {
        final w = await _World.create(
          retryAfterCap: photosSearchRetryAfterCap,
          automaticReloadLimit: null,
        );
        final item = _item(1);
        w.loader.demand(item);
        await w.settle();
        w.calls[0].problem(
          429,
          'urn:stube:problem:rate-limited',
          headers: {'retry-after': '$seconds'},
        );
        await w.settle();
        final failure = w.loader.failureFor(item)! as PhotosThumbnailRetryable;
        expect(failure.retryAt, w.now.add(expected), reason: '$seconds s');
      }
    },
  );

  test(
    'thumbnail_derivative_unavailable_retries_the_same_version_once',
    () async {
      final w = await _World.create();
      final item = _item(1, thumbV: 'rev-7');
      w.loader.demand(item);
      await w.settle();
      w.calls[0].problem(404, 'urn:stube:problem:derivative-unavailable');
      await w.settle();
      expect(w.loader.failureFor(item), isA<PhotosThumbnailRetryable>());

      w.loader
        ..retry(item)
        ..retry(item);
      await w.settle();

      expect(w.calls, hasLength(2));
      expect(w.calls[1].request.url.path, w.calls[0].request.url.path);
      expect(w.calls[1].version, 'rev-7');
    },
  );

  test('thumbnail_stale_state_error_is_silent', () async {
    final w = await _World.create()
      ..honourAbort = false;
    final a = _item(1);
    w.loader.demand(a);
    await w.settle();
    w.generation++;
    w.calls[0].headers();
    await w.settle();

    expect(w.loader.failureFor(a), isNull);
    expect(w.loader.imageFor(a), isNull);
    expect(w.loader.inFlight, 0);
    expect(w.notifications, 0);
    w.loader.demand(a);
    await w.settle();
    expect(w.calls, hasLength(2), reason: 'a silent drop leaves no entry');
  });

  test('thumbnail_superseded_401_sends_no_replay_after_evict', () async {
    final w = await _World.create()
      ..honourAbort = false;
    final a = _item(1);
    w.loader.demand(a);
    await w.settle();

    w.loader.evict(a.id);
    final afterEvict = w.notifications;
    w.calls[0].problem(401, 'urn:stube:problem:unauthenticated');
    await w.settle();

    expect(w.calls, hasLength(1), reason: 'no replay');
    expect(w.refreshes, 0);
    expect(w.reauthentications, 0);
    expect(w.loader.failureFor(a), isNull);
    expect(w.notifications, afterEvict);
    expect(w.loader.inFlight, 0);
  });

  test(
    'thumbnail_superseded_401_sends_no_replay_after_a_new_thumb_version',
    () async {
      final w = await _World.create()
        ..honourAbort = false;
      w.loader.demand(_item(1));
      await w.settle();
      w.loader.demand(_item(1, thumbV: 'v2'));
      await w.settle();
      expect(w.calls, hasLength(2));

      w.calls[0].problem(401, 'urn:stube:problem:unauthenticated');
      await w.settle();

      expect(w.calls, hasLength(2), reason: 'v1 was not replayed');
      expect(w.reauthentications, 0);
      expect(w.loader.failureFor(_item(1, thumbV: 'v2')), isNull);
      await w.calls[1].succeed([5]);
      await w.settle();
      expect(_bytesOf(w.loader.imageFor(_item(1, thumbV: 'v2'))), [5]);
    },
  );

  test('thumbnail_dispose_stops_all_work', () async {
    final w = await _World.create(maxInFlight: 1);
    w.loader
      ..demand(_item(1))
      ..demand(_item(2));
    await w.settle();
    w.calls[0].headers();
    w.calls[0].send([1]);
    await w.settle();

    w.dispose();
    await w.settle();
    expect(w.calls[0].cancelled, isTrue);
    final count = w.notifications;
    w.calls[0].send([2]);
    await w.settle();
    expect(w.calls, hasLength(1), reason: 'queued work never starts');
    expect(w.notifications, count);
  });

  test('queued_thumbnail_is_not_sent_after_library_is_hidden', () async {
    final w = await _World.create(maxInFlight: 1);
    w.loader
      ..demand(_item(1))
      ..demand(_item(2));
    await w.settle();
    expect(w.calls, hasLength(1));

    w.visible = false;
    await w.calls.single.succeed([1]);
    await w.settle();
    expect(w.calls, hasLength(1), reason: 'queued request was deferred');
    expect(w.loader.imageFor(_item(2)), isNull);

    w.visible = true;
    w.loader.demand(_item(2));
    await w.settle();
    expect(w.calls, hasLength(2), reason: 'visible demand can recover');
    await w.calls.last.succeed([2]);
    await w.settle();
    expect(_bytesOf(w.loader.imageFor(_item(2))), [2]);
  });

  test(
    'thumbnail_scope_lost_before_a_queued_start_can_be_demanded_again',
    () async {
      final w = await _World.create(maxInFlight: 1);
      final items = [_item(1), _item(2)];
      final months = PhotosLibraryMonthLoader(
        readBuckets: () async => PhotosTimelineBucketList.fromJson({
          'buckets': [
            {'count': 2, 'etag': 'e', 'key': '2026-01'},
          ],
        }),
        readMonth: (key) async => PhotosTimelineBucketContents.fromJson({
          'items': [
            for (final item in items)
              {
                'archived': false,
                'favourite': false,
                'has_motion': false,
                'id': item.id,
                'kind': 'photo',
                'taken_local': '2026-01-05T10:00:00',
                'thumb_v': item.thumbV,
              },
          ],
        }),
        isSessionCurrent: () => true,
        refreshGeneration: () => 1,
      );
      await months.loadLatest();
      final scope = months.captureAcceptedMonth('2026-01')!;
      var owned = true;
      w.loader
        ..bindScopeGuard(
          (month, item, _) => owned && months.containsAcceptedItem(month, item),
        )
        ..demand(items[0], scope: scope)
        ..demand(items[1], scope: scope);
      await w.settle();
      expect(w.calls, hasLength(1));

      owned = false;
      await w.calls.single.succeed([1]);
      await w.settle();
      expect(w.calls, hasLength(1), reason: 'nothing is sent while not owned');

      owned = true;
      w.loader.demand(items[1], scope: scope);
      await w.settle();
      expect(w.calls, hasLength(2), reason: 'the queued tile asks again');
      await w.calls.last.succeed([2]);
      await w.settle();
      expect(_bytesOf(w.loader.imageFor(items[1], scope: scope)), [2]);

      w.loader.demand(items[0], scope: scope);
      await w.settle();
      expect(
        w.calls,
        hasLength(3),
        reason: 'so does the tile that was loading',
      );
      await w.calls.last.succeed([3]);
      await w.settle();
      expect(_bytesOf(w.loader.imageFor(items[0], scope: scope)), [3]);
    },
  );

  group('decoded images leave the shared image cache', () {
    Future<_World> loaded(WidgetTester tester) async {
      final w = await _World.create();
      w.loader.demand(_item(1));
      await w.settle();
      await w.calls[0].succeed(_png);
      await w.settle();
      final image = w.loader.imageFor(_item(1))!;
      final done = Completer<void>();
      final stream = image.resolve(ImageConfiguration.empty);
      stream.addListener(ImageStreamListener((_, _) => done.complete()));
      await done.future;
      expect(_cached(image), isTrue);
      return w;
    }

    testWidgets(
      'thumbnail_account_switch_evicts_decoded_image_and_exposes_nothing',
      (tester) async {
        await tester.runAsync(() async {
          final w = await loaded(tester);
          final x = _item(1);
          final oldImage = w.loader.imageFor(x)!;
          expect(_cached(oldImage), isTrue);

          w.newGeneration(accountKey: 'account-b');
          await w.settle();

          expect(_cached(oldImage), isFalse);
          expect(w.loader.imageFor(x), isNull);
          expect(w.loader.failureFor(x), isNull);

          w.loader.demand(x);
          await w.settle();
          expect(w.loader.imageFor(x), isNull, reason: 'b has not answered');
          expect(w.loader.failureFor(x), isNull);

          await w.calls[1].succeed(_otherPng);
          await w.settle();
          final newImage = w.loader.imageFor(x)!;
          expect(identical(newImage, oldImage), isFalse);
          expect(newImage == oldImage, isFalse);
          expect(_bytesOf(newImage), _otherPng);
        });
      },
    );

    for (final (name, leave) in <(String, void Function(_World))>[
      ('evict', (w) => w.loader.evict(_item(1).id)),
      (
        'thumb_version_replacement',
        (w) => w.loader.demand(_item(1, thumbV: 'v2')),
      ),
      ('reset', (w) => w.newGeneration()),
      ('dispose', (w) => w.dispose()),
    ]) {
      testWidgets('thumbnail_image_cache_is_cleared_on_$name', (tester) async {
        await tester.runAsync(() async {
          final w = await loaded(tester);
          final image = w.loader.imageFor(_item(1))!;

          leave(w);
          await w.settle();

          expect(_cached(image), isFalse);
        });
      });
    }
  });
}

bool _cached(ImageProvider image) => PaintingBinding.instance.imageCache
    .statusForKey(image as MemoryImage)
    .tracked;
