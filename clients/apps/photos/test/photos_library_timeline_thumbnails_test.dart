import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/vertical_scrollable.dart';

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

/// Waits for each tile's decoded frame and checks it is the asset's own.
Future<void> _expectOwnFrames(
  WidgetTester tester,
  Iterable<PhotosTimelineBucketItem> items, {
  int widthOffset = 0,
}) async {
  RawImage rawOf(PhotosTimelineBucketItem item) => tester.widget<RawImage>(
    find.descendant(of: _tile(item), matching: find.byType(RawImage)),
  );
  for (var i = 0; i < 200; i++) {
    final ready = items.every(
      (item) =>
          find
              .descendant(of: _tile(item), matching: find.byType(RawImage))
              .evaluate()
              .isNotEmpty &&
          rawOf(item).image != null,
    );
    if (ready) break;
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 10)),
    );
    await tester.pump();
  }
  for (final item in items) {
    final frame = rawOf(item).image;
    expect(frame, isNotNull, reason: 'tile ${_widthOf(item)} decoded');
    expect(
      frame!.width,
      widthOffset + _widthOf(item),
      reason: 'tile shows its own frame',
    );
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

/// Answers every request at once with a PNG.
class _Transport extends http.BaseClient {
  _Transport(this.widthOffset);

  /// Added to every asset's width, so another account's frames differ.
  final int widthOffset;

  final demanded = <String>[];
  var open = 0;
  var maxOpen = 0;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final uuid = request.url.pathSegments.firstWhere(
      (s) => RegExp(r'^[0-9a-f-]{36}$').hasMatch(s),
      orElse: () => '',
    );
    demanded.add(uuid);
    open++;
    if (open > maxOpen) maxOpen = open;
    Stream<List<int>> body(List<int> bytes) async* {
      try {
        yield bytes;
      } finally {
        open--;
      }
    }

    return http.StreamedResponse(
      body(_pngWide(widthOffset + int.parse(uuid.substring(uuid.length - 12)))),
      200,
    );
  }
}

/// A real `PhotosLibraryClient` over a fake transport.
class _Source {
  _Source._(this.transport, this.client);

  final _Transport transport;
  final PhotosLibraryClient client;

  static Future<_Source> create([int widthOffset = 0]) async {
    final temp = await Directory.systemTemp.createTemp('timeline-thumbnails');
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
    final transport = _Transport(widthOffset);
    return _Source._(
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
    );
  }

  Future<Stream<List<int>>> fetch({
    required String assetId,
    required String thumbV,
    required ThumbnailTransfer transfer,
    required bool Function() canSendRequest,
  }) {
    // The token lock uses real timers and files, so the call runs outside the
    // test's fake-async zone.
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
}

class _Harness {
  _Harness(this._items, this.source) {
    loader = PhotosLibraryThumbnailLoader(accountKey: 'a', fetch: source.fetch);
    addTearDown(loader.dispose);
  }

  final _Source source;
  late final PhotosLibraryThumbnailLoader loader;

  List<PhotosTimelineBucketItem> _items;
  late var _months = _monthsFor(_items);

  static List<PhotosLibraryTimelineMonth> _monthsFor(
    List<PhotosTimelineBucketItem> items,
  ) => [
    PhotosLibraryTimelineMonth('2026-01', count: items.length, items: items),
  ];

  set items(List<PhotosTimelineBucketItem> value) {
    _items = value;
    _months = _monthsFor(value);
  }

  Widget get widget => MaterialApp(
    theme: StubeTheme.light(),
    localizationsDelegates: GlobalMaterialLocalizations.delegates,
    supportedLocales: const [Locale('en', 'US')],
    home: Scaffold(
      body: PhotosLibraryTimelineThumbnails(months: _months, loader: loader),
    ),
  );
}

bool _cached(ImageProvider image) => PaintingBinding.instance.imageCache
    .statusForKey(image as MemoryImage)
    .tracked;

Future<void> _settle(WidgetTester tester, _Harness h) async {
  var idle = 0;
  for (var i = 0; i < 200 && idle < 3; i++) {
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 5)),
    );
    await tester.pump();
    idle = h.loader.inFlight == 0 ? idle + 1 : 0;
  }
}

Finder _tile(PhotosTimelineBucketItem item) =>
    find.byWidgetPredicate((w) => w is StubeMediaTile && w.item.id == item.id);

ImageProvider? _thumb(WidgetTester tester, PhotosTimelineBucketItem item) =>
    tester.widget<StubeMediaTile>(_tile(item)).item.thumb;

void _phone(WidgetTester tester) {
  tester.view.physicalSize = const Size(390, 844);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
}

Future<_Harness> _mount(
  WidgetTester tester,
  List<PhotosTimelineBucketItem> items,
) async {
  _phone(tester);
  final source = (await tester.runAsync(_Source.create))!;
  final h = _Harness(items, source);
  await tester.pumpWidget(h.widget);
  await _settle(tester, h);
  return h;
}

void main() {
  testWidgets(
    'timeline_thumbnails_show_server_thumbnails_for_a_populated_month',
    (tester) async {
      // Unalbumed library grants look like any other item to this widget.
      final items = [for (var i = 1; i <= 6; i++) _item(i)];
      final h = await _mount(tester, items);

      expect(find.byType(StubeMediaTile), findsNWidgets(6));
      for (final item in items) {
        final image = h.loader.imageFor(item);
        expect(image, isNotNull);
        expect(identical(_thumb(tester, item), image), isTrue);
      }
      expect(
        h.source.transport.demanded.toSet(),
        items.map((i) => i.id.split(':').last).toSet(),
      );
      expect(h.source.transport.maxOpen, lessThanOrEqualTo(6));
      await _expectOwnFrames(tester, items);
    },
  );

  testWidgets('timeline_thumbnails_redemand_visible_tiles_after_reset', (
    tester,
  ) async {
    final items = [for (var i = 1; i <= 4; i++) _item(i)];
    final h = await _mount(tester, items);
    final old = [for (final i in items) h.loader.imageFor(i)! as MemoryImage];
    expect(old.every(_cached), isTrue, reason: 'the tiles decoded them');

    final fakeB = (await tester.runAsync(() => _Source.create(100)))!;
    h.loader.reset(accountKey: 'b', fetch: fakeB.fetch);
    await _settle(tester, h);

    expect(
      fakeB.transport.demanded.toSet(),
      items.map((i) => i.id.split(':').last).toSet(),
    );
    expect(old.any(_cached), isFalse);
    for (final item in items) {
      final image = h.loader.imageFor(item);
      expect(image, isNotNull);
      expect(old.any((o) => identical(o, image)), isFalse);
      expect(identical(_thumb(tester, item), image), isTrue);
    }
    await _expectOwnFrames(tester, items, widthOffset: 100);
  });

  testWidgets('timeline_thumbnails_never_disposes_the_loader', (tester) async {
    final items = [for (var i = 1; i <= 2; i++) _item(i)];
    final h = await _mount(tester, items);

    await tester.pumpWidget(const SizedBox());
    final sourceB = (await tester.runAsync(_Source.create))!;
    h.loader.reset(accountKey: 'b', fetch: sourceB.fetch);
    h.loader.demand(items[1]);
    await _settle(tester, h);

    expect(h.loader.imageFor(items[1]), isNotNull);
    expect(tester.takeException(), isNull);
  });

  testWidgets('timeline_thumbnails_reset_redemands_exactly_the_visible_tiles', (
    tester,
  ) async {
    final items = [for (var i = 1; i <= 90; i++) _item(i)];
    final h = await _mount(tester, items);
    await tester.drag(
      find.byType(CustomScrollView).first,
      const Offset(0, -1500),
    );
    await tester.pump();
    await _settle(tester, h);

    final scrollable = find.descendant(
      of: find.byType(PhotosLibraryTimelineThumbnails),
      matching: verticalScrollable,
    );
    final viewport = tester.getRect(scrollable.first);
    final visible = {
      for (final item in items)
        if (_tile(item).evaluate().isNotEmpty &&
            tester.getRect(_tile(item)).overlaps(viewport))
          item.id.split(':').last,
    };
    expect(visible.length, inInclusiveRange(6, 24));
    expect(visible.length, lessThan(items.length));
    expect(visible.contains(items.first.id.split(':').last), isFalse);

    final fakeB = (await tester.runAsync(_Source.create))!;
    h.loader.reset(accountKey: 'b', fetch: fakeB.fetch);
    await _settle(tester, h);

    final asked = fakeB.transport.demanded;
    expect(asked.toSet(), visible, reason: 'exactly the visible tiles');
    expect(asked.length, visible.length, reason: 'each once');
  });

  testWidgets(
    'timeline_thumbnails_withdrawn_slot_shows_the_neighbours_own_frame',
    (tester) async {
      final items = [for (var i = 1; i <= 4; i++) _item(i)];
      final h = await _mount(tester, items);
      await _expectOwnFrames(tester, items);
      final slot = tester.getTopLeft(_tile(items[1]));

      h.items = [items[0], items[2], items[3]];
      await tester.pumpWidget(h.widget);
      await _settle(tester, h);

      expect(_tile(items[1]), findsNothing);
      expect(tester.getTopLeft(_tile(items[2])), slot);
      await _expectOwnFrames(tester, [items[2]]);
    },
  );
}
