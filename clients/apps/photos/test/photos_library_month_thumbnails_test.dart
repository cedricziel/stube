import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_month_grid.dart';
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

StubeProblem _problem(String type, int status) =>
    StubeProblem(type: type, title: 't', status: status);

const _forbidden = 'urn:stube:problem:forbidden';
const _notFound = 'urn:stube:problem:not-found';
const _unauthenticated = 'urn:stube:problem:unauthenticated';

class _Store implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

/// Answers every request at once: a PNG, or the problem chosen for that asset
/// and version.
class _Transport extends http.BaseClient {
  _Transport(this.failures, this.widthOffset);

  final Map<String, StubeProblem> failures;

  /// Added to every asset's width, so another account's frames differ.
  final int widthOffset;

  /// Requests for `uuid|version` wait here until completed.
  final holds = <String, Completer<void>>{};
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

    final key = '$uuid|${request.url.queryParameters['v']}';
    await holds[key]?.future;
    final failure = failures[key];
    if (failure == null) {
      return http.StreamedResponse(
        body(
          _pngWide(widthOffset + int.parse(uuid.substring(uuid.length - 12))),
        ),
        200,
      );
    }
    return http.StreamedResponse(
      body(
        utf8.encode(
          jsonEncode({
            'type': failure.type,
            'title': failure.title,
            'status': failure.status,
          }),
        ),
      ),
      failure.status,
      headers: {'content-type': 'application/problem+json'},
    );
  }
}

/// A real `PhotosLibraryClient` over a fake transport.
class _Source {
  _Source._(this.transport, this.client);

  final _Transport transport;
  final PhotosLibraryClient client;

  static Future<_Source> create([
    Map<String, StubeProblem> failures = const {},
    int widthOffset = 0,
  ]) async {
    final temp = await Directory.systemTemp.createTemp('month-thumbnails');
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
    final transport = _Transport(failures, widthOffset);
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
  _Harness(this.items, this.source) {
    loader = loaderFor(source);
    loaderNames[loader] = 'A';
  }

  /// Names loaders so the log can say which one the parent built with.
  final loaderNames = <PhotosLibraryThumbnailLoader, String>{};
  var _lastBuilt = 'A';

  PhotosLibraryThumbnailLoader loaderFor(_Source source, {String key = 'a'}) {
    final loader = PhotosLibraryThumbnailLoader(
      accountKey: key,
      fetch: source.fetch,
    );
    addTearDown(loader.dispose);
    return loader;
  }

  List<PhotosTimelineBucketItem> items;
  final _Source source;
  late PhotosLibraryThumbnailLoader loader;
  final removed = <PhotosTimelineBucketItem>[];
  var reauthentications = 0;
  VoidCallback? onLoadOlder;

  /// Callbacks in the order the screen saw them.
  final events = <String>[];

  /// Runs inside `onReauthenticate`.
  void Function()? onReauthenticateHook;

  /// Runs inside `onRemoved`, as the screen's handler would.
  void Function(PhotosTimelineBucketItem item)? onRemovedHook;
  final _rebuild = ValueNotifier<int>(0);

  /// Rebuilds the widget with the current [items] and [loader].
  void rebuild() => _rebuild.value++;

  Widget get widget => MaterialApp(
    theme: StubeTheme.light(),
    localizationsDelegates: GlobalMaterialLocalizations.delegates,
    supportedLocales: const [Locale('en', 'US')],
    home: Scaffold(
      body: ListenableBuilder(
        listenable: _rebuild,
        builder: (context, _) {
          final name = loaderNames[loader];
          if (name != null && name != _lastBuilt) {
            _lastBuilt = name;
            events.add('built:$name');
          }
          return PhotosLibraryMonthThumbnails(
            bucketKey: '2026-01',
            items: items,
            loader: loader,
            onRemoved: (item) {
              removed.add(item);
              events.add('removed:${_widthOf(item)}');
              onRemovedHook?.call(item);
            },
            onReauthenticate: () {
              reauthentications++;
              events.add('reauth');
              onReauthenticateHook?.call();
            },
            onLoadOlder: onLoadOlder,
          );
        },
      ),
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
  List<PhotosTimelineBucketItem> items, [
  Map<String, StubeProblem> failures = const {},
  bool preload = false,
  void Function(_Harness h)? beforeMount,
]) async {
  _phone(tester);
  final source = (await tester.runAsync(() => _Source.create(failures)))!;
  final h = _Harness(items, source);
  if (preload) {
    // The loader holds every outcome before the widget first looks.
    items.forEach(h.loader.demand);
    await _settle(tester, h);
  }
  beforeMount?.call(h);
  await tester.pumpWidget(h.widget);
  await _settle(tester, h);
  return h;
}

void main() {
  testWidgets('month_thumbnails_show_server_thumbnails_for_a_populated_month', (
    tester,
  ) async {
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
    expect(h.removed, isEmpty);
    expect(h.reauthentications, 0);
  });

  testWidgets(
    'month_thumbnails_keep_older_action_after_real_loader_decode_rebuilds',
    (tester) async {
      final items = [_item(21), _item(22)];
      var actions = 0;
      void loadOlder() => actions++;
      _phone(tester);
      final source = (await tester.runAsync(() => _Source.create()))!;
      final h = _Harness(items, source)..onLoadOlder = loadOlder;
      await tester.pumpWidget(h.widget);

      PhotosLibraryMonthGrid currentGrid() =>
          tester.widget(find.byType(PhotosLibraryMonthGrid));

      expect(identical(currentGrid().onLoadOlder, loadOlder), isTrue);

      await _expectOwnFrames(tester, items);
      expect(identical(currentGrid().onLoadOlder, loadOlder), isTrue);
      final olderButton = find.byKey(
        const ValueKey('photos-library-older-action'),
      );
      expect(olderButton, findsOneWidget);
      expect(tester.widget<TextButton>(olderButton).onPressed, isNotNull);
      await tester.tap(olderButton);

      expect(actions, 1);
      expect(tester.takeException(), isNull);
    },
  );

  for (final (name, type) in [
    ('forbidden', _forbidden),
    ('not_found', _notFound),
  ]) {
    testWidgets('month_thumbnails_${name}_removes_only_that_tile', (
      tester,
    ) async {
      final items = [for (var i = 1; i <= 4; i++) _item(i)];
      final h = await _mount(tester, items, {
        _key(items[1], 'v1'): _problem(type, 403),
      });

      expect(_tile(items[1]), findsNothing);
      expect(find.byType(StubeMediaTile), findsNWidgets(3));
      expect(h.removed, [items[1]]);
      for (final item in [items[0], items[2], items[3]]) {
        expect(identical(_thumb(tester, item), h.loader.imageFor(item)), true);
      }
      await _expectOwnFrames(tester, [items[0], items[2], items[3]]);
      // The neighbour that shifted into the slot shows its own image.
      expect(
        tester.getTopLeft(_tile(items[2])),
        isNot(tester.getTopLeft(_tile(items[3]))),
      );
    });

    testWidgets(
      'photos_library_thumbnail_${name}_removes_only_asset_and_evicts_decoded_image',
      (tester) async {
        final items = [for (var i = 1; i <= 3; i++) _item(i)];
        final h = await _mount(tester, items, {
          _key(items[1], 'v2'): _problem(type, 404),
        });
        final oldImage = h.loader.imageFor(items[1])! as MemoryImage;
        final neighbour = h.loader.imageFor(items[2]);
        expect(_cached(oldImage), isTrue, reason: 'the tile decoded it');

        final updated = _item(2, thumbV: 'v2');
        h.items = [items[0], updated, items[2]];
        await tester.pumpWidget(h.widget);
        await _settle(tester, h);

        expect(_tile(updated), findsNothing);
        expect(_cached(oldImage), isFalse);
        expect(
          find.byWidgetPredicate(
            (w) => w is Image && identical(w.image, oldImage),
          ),
          findsNothing,
        );
        expect(identical(_thumb(tester, items[2]), neighbour), isTrue);
        expect(h.removed, [updated]);
      },
    );
  }

  testWidgets('month_thumbnails_forward_reauthentication_once', (tester) async {
    final items = [for (var i = 1; i <= 3; i++) _item(i)];
    final h = await _mount(tester, items, {
      _key(items[0], 'v1'): _problem(_unauthenticated, 401),
      _key(items[1], 'v1'): _problem(_unauthenticated, 401),
    });

    expect(h.reauthentications, 1);
    expect(find.byType(StubeMediaTile), findsNWidgets(3));
    expect(h.removed, isEmpty);
  });

  testWidgets('month_thumbnails_redemand_visible_tiles_after_reset', (
    tester,
  ) async {
    final items = [for (var i = 1; i <= 4; i++) _item(i)];
    final h = await _mount(tester, items);
    final old = [for (final i in items) h.loader.imageFor(i)! as MemoryImage];
    expect(old.every(_cached), isTrue, reason: 'the tiles decoded them');

    final fakeB = (await tester.runAsync(() => _Source.create(const {}, 100)))!;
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

  testWidgets('month_thumbnails_never_disposes_the_loader', (tester) async {
    final items = [for (var i = 1; i <= 2; i++) _item(i)];
    final h = await _mount(tester, items, {
      _key(items[0], 'v1'): _problem(_unauthenticated, 401),
    });
    expect(h.reauthentications, 1);

    await tester.pumpWidget(const SizedBox());
    final sourceB = (await tester.runAsync(_Source.create))!;
    h.loader.reset(accountKey: 'b', fetch: sourceB.fetch);
    h.loader.demand(items[1]);
    await _settle(tester, h);

    expect(h.loader.imageFor(items[1]), isNotNull);
    expect(h.reauthentications, 1);
    expect(tester.takeException(), isNull);
  });

  group('failure reports belong to the current loader', () {
    final items = [for (var i = 1; i <= 3; i++) _item(i)];

    Future<_Source> source(
      WidgetTester tester, [
      Map<String, StubeProblem> failures = const {},
    ]) async => (await tester.runAsync(() => _Source.create(failures)))!;

    /// A loader that already holds its outcomes when the widget meets it.
    Future<PhotosLibraryThumbnailLoader> preloaded(
      WidgetTester tester,
      _Harness h,
      Map<String, StubeProblem> failures,
    ) async {
      final loader = h.loaderFor(await source(tester, failures));
      items.forEach(loader.demand);
      for (var i = 0; i < 100 && (loader.inFlight > 0 || i < 5); i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 5)),
        );
      }
      return loader;
    }

    Future<void> swapTo(
      WidgetTester tester,
      _Harness h,
      PhotosLibraryThumbnailLoader loader,
    ) async {
      h.loader = loader;
      h.rebuild();
      await tester.pump();
      await _settle(tester, h);
    }

    testWidgets(
      'month_thumbnails_replacement_loader_forwards_its_own_removal',
      (tester) async {
        final failures = {_key(items[0], 'v1'): _problem(_forbidden, 403)};
        final h = await _mount(tester, items, failures);
        expect(h.removed, [items[0]]);

        final b = await preloaded(tester, h, failures);
        await swapTo(tester, h, b);

        expect(h.removed, [items[0], items[0]], reason: 'once more, for B');
      },
    );

    testWidgets(
      'month_thumbnails_replacement_loader_forwards_its_own_reauthentication',
      (tester) async {
        final failures = {
          _key(items[0], 'v1'): _problem(_unauthenticated, 401),
        };
        final h = await _mount(tester, items, failures);
        expect(h.reauthentications, 1);

        final b = await preloaded(tester, h, failures);
        await swapTo(tester, h, b);

        expect(h.reauthentications, 2);
      },
    );

    for (final key in ['a', 'b']) {
      testWidgets(
        'month_thumbnails_reset_inside_on_removed_drops_stale_removals'
        '_${key == 'a' ? 'same' : 'other'}_account',
        (tester) async {
          final failures = {
            _key(items[0], 'v1'): _problem(_forbidden, 403),
            _key(items[1], 'v1'): _problem(_notFound, 404),
          };
          final fresh = await source(tester, {
            _key(items[0], 'v1'): _problem(_forbidden, 403),
          });
          final h = await _mount(tester, items, failures, true, (h) {
            h.onRemovedHook = (item) {
              h.onRemovedHook = null;
              h.loader.reset(accountKey: key, fetch: fresh.fetch);
            };
          });

          expect(h.removed, [items[0], items[0]], reason: 'Y never, X again');
          expect(h.reauthentications, 0);
        },
      );
    }

    testWidgets('month_thumbnails_swap_inside_on_removed_drops_stale_events', (
      tester,
    ) async {
      final failures = {
        _key(items[0], 'v1'): _problem(_forbidden, 403),
        _key(items[1], 'v1'): _problem(_notFound, 404),
      };
      final b = (await source(tester));
      final h = await _mount(tester, items, failures, true, (h) {
        final loaderB = h.loaderFor(b);
        h.onRemovedHook = (item) {
          h.onRemovedHook = null;
          h.loader = loaderB;
          h.rebuild();
        };
      });

      expect(h.removed, [items[0]], reason: 'nothing from A after the swap');
      expect(h.reauthentications, 0);
    });
  });

  testWidgets('month_thumbnails_reset_redemands_exactly_the_visible_tiles', (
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
      of: find.byType(PhotosLibraryMonthThumbnails),
      matching: find.byType(Scrollable),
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

  group('dispatch waits for the parent', () {
    final items = [for (var i = 1; i <= 4; i++) _item(i)];

    for (final byReauthentication in [false, true]) {
      testWidgets('month_thumbnails_successive_completions_before_swap_rebuild_'
          'forward_nothing_stale${byReauthentication ? '_after_reauth' : ''}', (
        tester,
      ) async {
        final failures = {
          _key(items[0], 'v1'): byReauthentication
              ? _problem(_unauthenticated, 401)
              : _problem(_forbidden, 403),
          _key(items[1], 'v1'): _problem(_notFound, 404),
        };
        final b = (await tester.runAsync(
          () =>
              _Source.create({_key(items[2], 'v1'): _problem(_forbidden, 403)}),
        ))!;
        final aNotified = Completer<void>();
        final h = await _mount(tester, items, failures, false, (h) {
          for (final i in [0, 1]) {
            h.source.transport.holds[_key(items[i], 'v1')] = Completer<void>();
          }
          final loaderB = h.loaderFor(b);
          h.loaderNames[loaderB] = 'B';
          final a = h.loader;
          void onA() {
            if (a.failureFor(items[1]) is PhotosThumbnailRemoved &&
                !aNotified.isCompleted) {
              h.events.add('A-notified:2');
              aNotified.complete();
            }
          }

          a.addListener(onA);
          addTearDown(() => a.removeListener(onA));
          void swapAndFailAgain() {
            h.onRemovedHook = null;
            h.onReauthenticateHook = null;
            h.loader = loaderB;
            h.rebuild();
            // A completes again before the parent rebuilt with B.
            h.source.transport.holds[_key(items[1], 'v1')]!.complete();
          }

          h.onRemovedHook = (_) => swapAndFailAgain();
          h.onReauthenticateHook = swapAndFailAgain;
        });
        final first = byReauthentication ? 'reauth' : 'removed:1';
        h.source.transport.holds.remove(_key(items[0], 'v1'))!.complete();
        // Pump only until the first callback ran; its swap is now pending.
        for (var i = 0; i < 200 && h.events.isEmpty; i++) {
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 5)),
          );
          await tester.pump();
        }
        expect(h.events, [first]);

        // A reports item 2 while the parent's rebuild with B is still pending.
        // Let A's request finish without drawing a frame: microtasks only.
        for (var i = 0; i < 400 && !aNotified.isCompleted; i++) {
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 5)),
          );
          await tester.idle();
        }
        expect(aNotified.isCompleted, isTrue, reason: 'A notified item 2');
        expect(h.events, [first, 'A-notified:2'], reason: 'before built:B');
        expect(h.loaderNames[h.loader], 'B');

        await tester.pump();
        await _settle(tester, h);

        expect(h.events, [
          first,
          'A-notified:2',
          'built:B',
          'removed:3',
        ], reason: "A's item 2 is never forwarded; B's own failure is");
      });
    }

    testWidgets('month_thumbnails_forwards_reauthentication_before_removals', (
      tester,
    ) async {
      final h = await _mount(tester, items, {
        _key(items[0], 'v1'): _problem(_forbidden, 403),
        _key(items[2], 'v1'): _problem(_unauthenticated, 401),
      }, true);

      expect(h.events, ['reauth', 'removed:1']);
    });
  });

  testWidgets(
    'month_thumbnails_withdrawn_slot_shows_the_neighbours_own_frame',
    (tester) async {
      final items = [for (var i = 1; i <= 4; i++) _item(i)];
      final h = await _mount(tester, items, {
        _key(items[1], 'v2'): _problem(_forbidden, 403),
      });
      await _expectOwnFrames(tester, items);
      final slot = tester.getTopLeft(_tile(items[1]));
      final before = tester.widget<RawImage>(
        find.descendant(of: _tile(items[1]), matching: find.byType(RawImage)),
      );
      expect(before.image!.width, _widthOf(items[1]));

      h.items = [items[0], _item(2, thumbV: 'v2'), items[2], items[3]];
      h.rebuild();
      await tester.pump();
      await _settle(tester, h);

      final inSlot = [
        for (final item in [items[0], items[2], items[3]])
          if (tester.getTopLeft(_tile(item)) == slot) item,
      ];
      expect(inSlot, [items[2]], reason: 'the next asset moved into the slot');
      await _expectOwnFrames(tester, inSlot);
    },
  );
}
