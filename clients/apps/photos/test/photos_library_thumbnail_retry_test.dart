import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' show Tristate;

import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_month_thumbnails.dart';
import 'package:photos/photos_library_thumbnail_loader.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

PhotosTimelineBucketItem _item(int n, {String thumbV = 'v1'}) =>
    PhotosTimelineBucketItem(
      archived: false,
      favourite: false,
      hasMotion: false,
      id:
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-'
          '${n.toString().padLeft(12, '0')}',
      kind: 'photo',
      takenLocal: '2026-01-01T00:00:00',
      thumbV: thumbV,
    );

String _key(PhotosTimelineBucketItem item, String thumbV) =>
    '${item.id.split(':').last}|$thumbV';

StubeProblem _problem(String type, int status, {Duration? retryAfter}) =>
    StubeProblem(
      type: type,
      title: 't',
      status: status,
      retryAfter: retryAfter,
    );

const _unavailable = 'urn:stube:problem:derivative-unavailable';
const _forbidden = 'urn:stube:problem:forbidden';
const _notFound = 'urn:stube:problem:not-found';
const _unauthenticated = 'urn:stube:problem:unauthenticated';

/// A decodable grayscale PNG `width` pixels wide and one high, so a decoded
/// frame says which asset it belongs to.
Uint8List _pngWide(int width) {
  final crcTable = List<int>.generate(256, (n) {
    var c = n;
    for (var k = 0; k < 8; k++) {
      c = c & 1 == 1 ? 0xedb88320 ^ (c >> 1) : c >> 1;
    }
    return c;
  });
  int crc(List<int> bytes) {
    var c = 0xffffffff;
    for (final b in bytes) {
      c = crcTable[(c ^ b) & 0xff] ^ (c >> 8);
    }
    return c ^ 0xffffffff;
  }

  List<int> chunk(String type, List<int> data) {
    final body = [...type.codeUnits, ...data];
    return [
      ...(ByteData(4)..setUint32(0, data.length)).buffer.asUint8List(),
      ...body,
      ...(ByteData(4)..setUint32(0, crc(body))).buffer.asUint8List(),
    ];
  }

  final header = ByteData(13)
    ..setUint32(0, width)
    ..setUint32(4, 1)
    ..setUint8(8, 8)
    ..setUint8(9, 0);
  return Uint8List.fromList([
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, //
    ...chunk('IHDR', header.buffer.asUint8List()),
    ...chunk('IDAT', zlib.encode([0, ...List<int>.filled(width, 128)])),
    ...chunk('IEND', const []),
  ]);
}

int _widthOf(PhotosTimelineBucketItem item) =>
    int.parse(item.id.split(':').last.split('-').last);

class _Store implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

/// Answers each request at once: a PNG, or the problem set for that asset and
/// version. Every request is logged.
class _Transport extends http.BaseClient {
  _Transport(this.failures);

  final Map<String, StubeProblem> failures;
  final requests = <String>[];

  int count(PhotosTimelineBucketItem item) =>
      requests.where((r) => r.startsWith(item.id.split(':').last)).length;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final uuid = request.url.pathSegments.firstWhere(
      (s) => RegExp(r'^[0-9a-f-]{36}$').hasMatch(s),
      orElse: () => '',
    );
    final key = '$uuid|${request.url.queryParameters['v']}';
    requests.add(key);
    final failure = failures[key];
    if (failure == null) {
      return http.StreamedResponse(
        Stream.value(_pngWide(int.parse(uuid.substring(uuid.length - 12)))),
        200,
      );
    }
    return http.StreamedResponse(
      Stream.value(
        utf8.encode(
          jsonEncode({
            'type': failure.type,
            'title': failure.title,
            'status': failure.status,
          }),
        ),
      ),
      failure.status,
      headers: {
        'content-type': 'application/problem+json',
        if (failure.retryAfter != null)
          'retry-after': '${failure.retryAfter!.inSeconds}',
      },
    );
  }
}

class _World {
  _World(this.transport, this.client, this.clock);

  final _Transport transport;
  final PhotosLibraryClient client;
  DateTime clock;
  final removed = <PhotosTimelineBucketItem>[];
  var reauthentications = 0;
  late final PhotosLibraryThumbnailLoader loader;

  static Future<_World> create(
    WidgetTester tester,
    Map<String, StubeProblem> failures,
  ) async {
    final world = (await tester.runAsync(() async {
      final temp = await Directory.systemTemp.createTemp('thumbnail-retry');
      addTearDown(() => temp.delete(recursive: true));
      final origin = Uri.parse('https://photos.example.test');
      final tokens = TokenManager.forAccount(
        secrets: _Store(),
        accountId: 'stube:identity:account:photos',
        server: origin,
        tokenEndpoint: Uri.parse('https://photos.example.test/token'),
        clientId: 'stube-app',
        lockDirectory: temp,
        httpClient: MockClient(
          (_) async => http.Response(
            jsonEncode({
              'access_token': 'refreshed-access',
              'refresh_token': 'rotated-refresh',
              'expires_in': 3600,
            }),
            200,
            headers: {'content-type': 'application/json'},
          ),
        ),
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
      final transport = _Transport(failures);
      return _World(
        transport,
        PhotosLibraryClient(
          session: AccountSession(
            record: AccountRecord(
              server: origin,
              accountId: 'stube:identity:account:photos',
            ),
            server: Server(
              origin: origin,
              info: ServerInfo(name: 'Photos', version: '1', modules: const {}),
            ),
            tokens: tokens,
          ),
          httpClient: transport,
          isCurrent: () => true,
          refreshGeneration: () => 0,
          onReauthenticationRequired: (_) async {},
        ),
        DateTime.utc(2026, 1, 1),
      );
    }))!;
    world.loader = PhotosLibraryThumbnailLoader(
      accountKey: 'a',
      fetch: world.fetch,
      now: () => world.clock,
    );
    addTearDown(world.loader.dispose);
    return world;
  }

  /// The SDK call runs outside the fake-async zone: its token lock uses real
  /// timers and files.
  Future<Stream<List<int>>> fetch({
    required String assetId,
    required String thumbV,
    required ThumbnailTransfer transfer,
    required bool Function() canSendRequest,
  }) {
    final opened = Completer<Stream<List<int>>>();
    Zone.root.run(() {
      client
          .getAssetThumbnail(
            assetId: assetId,
            thumbV: thumbV,
            transfer: transfer,
            canSendRequest: canSendRequest,
          )
          .then(opened.complete, onError: opened.completeError);
    });
    return opened.future;
  }

  Widget widget(List<PhotosTimelineBucketItem> items) => MaterialApp(
    theme: StubeTheme.light(),
    localizationsDelegates: GlobalMaterialLocalizations.delegates,
    supportedLocales: const [Locale('en', 'US')],
    home: Scaffold(
      body: PhotosLibraryMonthThumbnails(
        bucketKey: '2026-01',
        items: items,
        loader: loader,
        now: () => clock,
        onRemoved: removed.add,
        onReauthenticate: () => reauthentications++,
      ),
    ),
  );
}

Future<void> _settle(WidgetTester tester, _World w) async {
  var idle = 0;
  for (var i = 0; i < 200 && idle < 3; i++) {
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 5)),
    );
    await tester.pump();
    idle = w.loader.inFlight == 0 ? idle + 1 : 0;
  }
}

Finder _tile(PhotosTimelineBucketItem item) =>
    find.byWidgetPredicate((w) => w is StubeMediaTile && w.item.id == item.id);

Finder _raw(PhotosTimelineBucketItem item) =>
    find.descendant(of: _tile(item), matching: find.byType(RawImage));

Future<void> _expectOwnFrame(
  WidgetTester tester,
  PhotosTimelineBucketItem item,
) async {
  for (var i = 0; i < 200; i++) {
    if (_raw(item).evaluate().isNotEmpty &&
        tester.widget<RawImage>(_raw(item)).image != null) {
      break;
    }
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 10)),
    );
    await tester.pump();
  }
  expect(tester.widget<RawImage>(_raw(item)).image!.width, _widthOf(item));
}

Future<_World> _mount(
  WidgetTester tester,
  List<PhotosTimelineBucketItem> items,
  Map<String, StubeProblem> failures,
) async {
  tester.view.physicalSize = const Size(390, 844);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final w = await _World.create(tester, failures);
  await tester.pumpWidget(w.widget(items));
  await _settle(tester, w);
  return w;
}

final _retry = find.widgetWithText(FilledButton, 'Retry');

void main() {
  final items = [for (var i = 1; i <= 4; i++) _item(i)];
  final x = items[1];

  testWidgets(
    'photos_library_derivative_unavailable_keeps_item_and_retries_thumb',
    (tester) async {
      final failures = {_key(x, 'v1'): _problem(_unavailable, 404)};
      final w = await _mount(tester, items, failures);
      final slot = tester.getRect(_tile(x));
      final neighbours = [
        for (final i in [0, 2, 3]) w.loader.imageFor(items[i]),
      ];
      expect(_retry, findsOneWidget);
      expect(w.transport.count(x), 1);

      failures.clear();
      await tester.tap(_retry);
      await _settle(tester, w);

      expect(w.transport.count(x), 2, reason: 'exactly one new fetch for X');
      expect(w.transport.requests.where((r) => r == _key(x, 'v1')).length, 2);
      for (final i in [0, 2, 3]) {
        expect(w.transport.count(items[i]), 1, reason: 'neighbours untouched');
      }
      expect(_retry, findsNothing);
      expect(tester.getRect(_tile(x)), slot, reason: 'same slot');
      await _expectOwnFrame(tester, x);
      expect([
        for (final i in [0, 2, 3]) w.loader.imageFor(items[i]),
      ], neighbours);
    },
  );

  testWidgets('thumbnail_retry_is_accessible', (tester) async {
    final semantics = tester.ensureSemantics();
    final w = await _mount(tester, items, {
      _key(x, 'v1'): _problem(_unavailable, 404),
    });
    final label = find.bySemanticsLabel(RegExp(r'^Retry thumbnail, '));

    expect(label, findsOneWidget, reason: 'one announcement');
    final data = tester.getSemantics(label).getSemanticsData();
    expect(data.flagsCollection.isButton, isTrue);
    expect(data.hasAction(SemanticsAction.tap), isTrue);
    expect(tester.getSize(_retry).height, greaterThanOrEqualTo(48));
    expect(tester.getSize(_retry).width, greaterThanOrEqualTo(48));

    tester.semantics.tap(find.semantics.byLabel(RegExp(r'^Retry thumbnail, ')));
    await _settle(tester, w);

    expect(w.transport.count(x), 2);
    semantics.dispose();
  });

  testWidgets('thumbnail_retry_waits_for_retry_after', (tester) async {
    final failures = {
      _key(x, 'v1'): _problem(
        'urn:stube:problem:unavailable',
        503,
        retryAfter: const Duration(seconds: 30),
      ),
    };
    final semantics = tester.ensureSemantics();
    final w = await _mount(tester, items, failures);
    final node = find.bySemanticsLabel(RegExp(r'^Retry thumbnail, '));
    SemanticsData data() => tester.getSemantics(node).getSemanticsData();

    // A screen reader hears a button that is unavailable, with no tap action.
    expect(data().flagsCollection.isButton, isTrue);
    expect(data().flagsCollection.isEnabled, Tristate.isFalse);
    expect(data().hasAction(SemanticsAction.tap), isFalse);

    expect(_retry, findsOneWidget);
    expect(tester.widget<FilledButton>(_retry).onPressed, isNull);
    await tester.tap(_retry, warnIfMissed: false);
    await _settle(tester, w);
    expect(w.transport.count(x), 1, reason: 'no fetch while it applies');

    failures.clear();
    w.clock = w.clock.add(const Duration(seconds: 30));
    await tester.pump(const Duration(seconds: 30));
    expect(tester.widget<FilledButton>(_retry).onPressed, isNotNull);

    expect(data().flagsCollection.isEnabled, Tristate.isTrue);
    expect(data().hasAction(SemanticsAction.tap), isTrue);

    tester.semantics.tap(find.semantics.byLabel(RegExp(r'^Retry thumbnail, ')));
    await _settle(tester, w);
    expect(w.transport.count(x), 2, reason: 'exactly one fetch');
    semantics.dispose();
  });

  testWidgets('thumbnail_removed_and_reauth_have_no_retry', (tester) async {
    final w = await _mount(tester, items, {
      _key(items[0], 'v1'): _problem(_forbidden, 403),
      _key(items[1], 'v1'): _problem(_notFound, 404),
      _key(items[2], 'v1'): _problem(_unauthenticated, 401),
    });

    expect(_tile(items[0]), findsNothing);
    expect(_tile(items[1]), findsNothing);
    expect(_tile(items[2]), findsOneWidget);
    expect(_retry, findsNothing);
    expect(w.reauthentications, 1);
    expect(w.removed.length, 2);
  });
}
