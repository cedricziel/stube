import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

const _zoomedSaid = 'Zoomed in. Reset zoom is available.';

PhotosTimelineBucketItem _item(int n) => PhotosTimelineBucketItem.fromJson({
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id': 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-00000000000$n',
  'kind': 'photo',
  'taken_local': '2026-04-05T12:00:00',
  'thumb_v': 'revision-$n',
});

class _Session extends Fake implements AccountSession {}

class _Client extends Fake implements OwnerAlbumContentsClient {
  _Client(this.photo);

  final Uint8List photo;
  final requests = <String>[];

  /// What the original answers; none by default, so asking for it fails the test.
  Future<Stream<List<int>>> Function()? original;

  @override
  Future<Stream<List<int>>> getAssetOriginal({
    required String assetId,
    bool Function()? canSendRequest,
    bool Function()? isFresh,
    ThumbnailTransfer? transfer,
  }) {
    requests.add('$assetId original');
    return original!();
  }

  @override
  bool get endSessionOnAuthenticationFailure => false;

  @override
  Future<Stream<List<int>>> getAssetThumbnail({
    required String assetId,
    required String variant,
    String? version,
    bool Function()? canSendRequest,
    bool Function()? isFresh,
    ThumbnailTransfer? transfer,
  }) {
    requests.add('$assetId $variant $version');
    return Future.value(Stream.value(photo));
  }
}

class _Host {
  _Host(this.tester, this.client);

  final WidgetTester tester;
  final _Client client;
  final stills = [for (var n = 1; n <= 3; n++) _item(n)];
  final at = ValueNotifier<int>(1);
  final ownership = ValueNotifier<int>(0);
  var sessionActive = true;
  var denied = 0;
  var now = DateTime(2026, 4, 5);
  DateTime? retryAfter;

  static Future<_Host> open(WidgetTester tester, {bool lone = false}) async {
    PaintingBinding.instance.imageCache
      ..clear()
      ..clearLiveImages();
    final png = (await tester.runAsync(() async {
      final recorder = ui.PictureRecorder();
      ui.Canvas(recorder).drawColor(
        ui.Color(StubeTheme.light().extension<StubeTokens>()!.colors.focus),
        ui.BlendMode.src,
      );
      final image = await recorder.endRecording().toImage(
        lone ? 300 : 400,
        lone ? 600 : 300,
      );
      final data = await image.toByteData(format: ui.ImageByteFormat.png);
      return data!.buffer.asUint8List();
    }))!;
    final host = _Host(tester, _Client(png));
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: const Scaffold(body: Text('Library')),
      ),
    );
    unawaited(
      tester
          .state<NavigatorState>(find.byType(Navigator))
          .push<void>(
            MaterialPageRoute<void>(
              builder: (_) => ValueListenableBuilder<int>(
                valueListenable: host.at,
                builder: (_, i, _) => PhotosLibraryStillPreview(
                  session: _Session(),
                  item: host.stills[i],
                  isSessionActive: (_) => host.sessionActive,
                  isCurrent: () => host.at.value == i,
                  ownershipChanges: host.ownership,
                  createClient: ({required session, required isCurrent}) =>
                      host.client,
                  onAssetDenied: () => host.denied++,
                  onReauthenticationRequired: () {},
                  now: () => host.now,
                  retryDeadline: () => host.retryAfter,
                  onRetryAfter: (until) => host.retryAfter = until,
                  order: lone
                      ? null
                      : PhotosLibraryStillOrder(host.stills, host.stills[i]),
                  onMove: host.move,
                ),
              ),
            ),
          ),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    return host;
  }

  bool move(PhotosLibraryStillDirection direction) {
    final to = switch (direction) {
      PhotosLibraryStillDirection.next => at.value + 1,
      PhotosLibraryStillDirection.previous => at.value - 1,
      PhotosLibraryStillDirection.first => 0,
      PhotosLibraryStillDirection.last => stills.length - 1,
    };
    if (to < 0 || to >= stills.length) return false;
    at.value = to;
    return true;
  }

  Future<void> show() async {
    await tester.pump();
    await tester.pump();
    await tester.runAsync(
      () => precacheImage(
        tester.widget<Image>(image).image,
        tester.element(image),
      ),
    );
    await tester.pump();
  }

  Finder get surface =>
      find.byKey(const ValueKey('photos-library-still-zoom-surface'));
  Finder get reset => find.byKey(const ValueKey('photos-library-still-reset'));
  Finder get image => find.byType(Image).first;
  Finder get original =>
      find.byKey(const ValueKey('photos-library-still-original'));
  Finder get next => find.byKey(const ValueKey('photos-library-still-next'));
  Finder get previous =>
      find.byKey(const ValueKey('photos-library-still-previous'));
  Finder get stop => find.byKey(const ValueKey('photos-library-still-image'));
  Finder get back => find.widgetWithIcon(IconButton, Icons.arrow_back);

  // Measure the painted image relative to the clip, including its zoom pivot.
  Matrix4 get _matrix =>
      tester.renderObject(image).getTransformTo(tester.renderObject(surface));

  double get scale => _matrix.getMaxScaleOnAxis();

  Offset get offset => Offset(_matrix.storage[12], _matrix.storage[13]);

  Offset get center => tester.getCenter(image);

  FocusNode node(Finder finder) =>
      (tester.widget(finder) as dynamic).focusNode as FocusNode;

  void focus(Finder finder) => node(finder).requestFocus();

  bool hasFocus(Finder finder) => node(finder).hasPrimaryFocus;

  List<String> said() => [
    for (final announcement in tester.takeAnnouncements()) announcement.message,
  ];

  Future<void> doubleTap([Offset? at]) async {
    await tester.tapAt(at ?? center);
    await tester.pump(const Duration(milliseconds: 60));
    await tester.tapAt(at ?? center);
    await tester.pump(const Duration(milliseconds: 400));
  }

  Future<void> pinch({required double from, required double to}) async {
    final c = center;
    final a = await tester.startGesture(c - Offset(from, 0), pointer: 1);
    final b = await tester.startGesture(c + Offset(from, 0), pointer: 2);
    for (var i = 1; i <= 8; i++) {
      final spread = from + (to - from) * i / 8;
      await a.moveTo(c - Offset(spread, 0));
      await b.moveTo(c + Offset(spread, 0));
      await tester.pump(const Duration(milliseconds: 16));
    }
    await a.up();
    await b.up();
    await tester.pump();
  }

  Future<void> zoomIn() async {
    await doubleTap();
    expect(scale, 2);
  }
}

void main() {
  Future<_Host> focusedPhoto(WidgetTester tester, {bool lone = false}) async {
    final host = await _Host.open(tester, lone: lone);
    await host.show();
    host.focus(host.stop);
    await tester.pump();
    return host;
  }

  testWidgets('photos_resize_keeps_zoom_and_pan', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1024, 768));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final host = await focusedPhoto(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.space);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pump();

    for (final window in const [
      Size(1024, 768),
      Size(320, 540),
      Size(1024, 768),
    ]) {
      await tester.binding.setSurfaceSize(window);
      await tester.pump();
      final size = tester.getSize(host.surface);
      expect(host.scale, 2);
      expect(host.offset.dx, closeTo(-size.width * .75, .01));
      expect(host.offset.dy, closeTo(-size.height * .75, .01));
      expect(host.at.value, 1);
      expect(host.client.requests, hasLength(1));
    }
  });

  testWidgets('photos_resize_retires_revoked_still', (tester) async {
    final host = await _Host.open(tester);
    await host.show();
    await host.zoomIn();
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.binding.setSurfaceSize(const Size(320, 540));
    host.sessionActive = false;
    host.ownership.value++;
    await tester.pump();
    expect(find.byType(RawImage, skipOffstage: false), findsNothing);
    expect(host.reset, findsNothing);
    expect(find.bySemanticsLabel('Photo preview'), findsNothing);
    expect(host.client.requests, hasLength(1));
  });

  testWidgets('arrow_keys_pan_to_the_edges_without_changing_photos', (
    tester,
  ) async {
    final host = await focusedPhoto(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.space);
    await tester.pump();
    final size = tester.getSize(host.surface);
    for (final key in [
      LogicalKeyboardKey.arrowRight,
      LogicalKeyboardKey.arrowDown,
    ]) {
      await tester.sendKeyDownEvent(key);
      for (var i = 0; i < 6; i++) {
        await tester.sendKeyRepeatEvent(key);
      }
      await tester.sendKeyUpEvent(key);
    }
    await tester.pump();
    expect(host.offset, Offset(-size.width, -size.height));
    for (var i = 0; i < 6; i++) {
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    }
    await tester.pump();
    expect(host.offset, Offset.zero);
    expect(host.scale, 2);
    expect(host.at.value, 1);
    expect(host.client.requests, hasLength(1));
  });

  testWidgets('arrow_keys_browse_once_per_press_within_the_month', (
    tester,
  ) async {
    final host = await focusedPhoto(tester);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.arrowRight);
    await host.show();
    expect(host.at.value, 2);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.arrowRight);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pump();
    expect(host.client.requests, hasLength(2));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.arrowLeft);
    await host.show();
    await tester.sendKeyRepeatEvent(LogicalKeyboardKey.arrowLeft);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.arrowLeft);
    await tester.pump();
    expect(host.at.value, 1);
    expect(host.hasFocus(host.stop), isTrue);
    expect(host.client.requests, hasLength(3));
  });

  testWidgets('zoom_blocks_month_jumps', (tester) async {
    final host = await focusedPhoto(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.space);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.end);
    await tester.sendKeyEvent(LogicalKeyboardKey.home);
    expect(host.at.value, 1);
    expect(host.scale, 2);
    expect(host.client.requests, hasLength(1));
  });

  testWidgets('arrow_keys_ignore_a_revoked_photo', (tester) async {
    final host = await focusedPhoto(tester);
    host.sessionActive = false;
    await tester.sendKeyEvent(LogicalKeyboardKey.end);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    expect(host.at.value, 1);
    expect(host.client.requests, hasLength(1));
  });

  testWidgets('arrow_keys_leave_a_single_photo_in_place', (tester) async {
    final host = await focusedPhoto(tester, lone: true);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
    await tester.pump();
    expect(host.at.value, 1);
    expect(host.client.requests, hasLength(1));
  });

  testWidgets('focused_photo_toggles_zoom_without_refetching', (tester) async {
    final host = await _Host.open(tester);
    await host.show();
    host.focus(host.stop);
    await tester.pump();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expect(host.scale, 2);
    expect(host.offset, -tester.getSize(host.surface).center(Offset.zero));
    await tester.sendKeyRepeatEvent(LogicalKeyboardKey.enter);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expect(host.scale, 2);
    await tester.sendKeyEvent(LogicalKeyboardKey.space);
    await tester.pump();
    expect(host.scale, 1);
    expect(host.hasFocus(host.stop), isTrue);
    expect(host.client.requests, hasLength(1));
  });

  testWidgets('photo_zoom_action_disappears_on_revocation', (tester) async {
    final host = await _Host.open(tester);
    await host.show();
    final photo = find.bySemanticsLabel('Photo preview');
    for (final scale in [2, 1, 2]) {
      final node = tester.getSemantics(photo);
      expect(node.getSemanticsData().hasAction(SemanticsAction.tap), isTrue);
      tester.binding.renderViews.first.owner!.semanticsOwner!.performAction(
        node.id,
        SemanticsAction.tap,
      );
      await tester.pump();
      expect(host.scale, scale);
    }
    host.sessionActive = false;
    host.ownership.value++;
    await tester.pump();
    expect(photo, findsNothing);
    expect(host.reset, findsNothing);
    expect(host.client.requests, hasLength(1));
  });

  testWidgets('photos_library_still_zoom_is_capped_at_5x', (tester) async {
    final host = await _Host.open(tester);
    host.client.original = () async => Stream.value(host.client.photo);
    await host.show();
    expect(host.scale, 1);
    await host.pinch(from: 40, to: 20);
    expect(host.scale, 1, reason: 'a pinch in at 1x never goes below 1x');
    await host.pinch(from: 20, to: 300);
    expect(host.scale, 5, reason: 'a wider pinch is clamped to 5x');
    await host.pinch(from: 300, to: 5);
    expect(host.scale, 1, reason: 'a pinch in never goes below 1x');
  });

  /// Lets a real decode finish and its frame show.
  Future<void> decode(WidgetTester tester) async {
    for (var i = 0; i < 10; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump();
    }
  }

  testWidgets('zoom_past_2x_loads_original', (tester) async {
    final host = await _Host.open(tester);
    final answer = Completer<Stream<List<int>>>();
    host.client.original = () => answer.future;
    await host.show();
    final asset = host.stills[1].id;
    await host.pinch(from: 20, to: 130);
    expect(host.client.requests.last, '$asset original');
    expect(find.text('Loading full detail…'), findsOneWidget);
    final before = tester.getRect(host.image);

    answer.complete(Stream.value(host.client.photo));
    await decode(tester);
    expect(host.original, findsOneWidget);
    expect(tester.getRect(host.original), before, reason: 'nothing moves');
    expect(
      host.scale,
      closeTo(before.width / tester.getSize(host.surface).width, .01),
    );
    expect(find.text('Loading full detail…'), findsNothing);

    await host.doubleTap();
    await host.pinch(from: 20, to: 130);
    expect(
      host.client.requests.where((request) => request.endsWith('original')),
      hasLength(1),
      reason: 'a loaded original is not read again',
    );
    await tester.tap(host.next);
    await tester.pump();
    expect(host.original, findsNothing, reason: 'it leaves with its photo');
  });

  testWidgets('original_that_fails_keeps_the_preview_and_can_be_asked_again', (
    tester,
  ) async {
    final host = await _Host.open(tester);
    host.client.original = () async => throw Exception('connection lost');
    await host.show();
    await host.pinch(from: 20, to: 130);
    await tester.pump();
    expect(find.text('Couldn’t load full detail'), findsOneWidget);
    expect(host.image, findsOneWidget);

    await host.doubleTap();
    host.client.original = () async => Stream.value(host.client.photo);
    await host.pinch(from: 20, to: 130);
    await decode(tester);
    expect(host.original, findsOneWidget);
  });

  testWidgets('original_waits_out_a_rate_limit', (tester) async {
    final host = await _Host.open(tester);
    host.client.original = () async => throw const StubeProblem(
      type: 'urn:stube:problem:rate-limited',
      title: 'Too many requests',
      status: 429,
      retryAfter: Duration(minutes: 1),
    );
    await host.show();
    await host.pinch(from: 20, to: 130);
    await tester.pump();
    host.client.original = () async => Stream.value(host.client.photo);
    await host.doubleTap();
    await host.pinch(from: 20, to: 130);
    await tester.pump();
    expect(host.client.requests, hasLength(2), reason: 'the wait still runs');
    expect(find.text('Couldn’t load full detail'), findsOneWidget);
    expect(host.image, findsOneWidget);

    host.now = host.now.add(const Duration(minutes: 1));
    await host.doubleTap();
    await host.pinch(from: 20, to: 130);
    await decode(tester);
    expect(host.original, findsOneWidget);
  });

  testWidgets('original_this_phone_cannot_decode_keeps_the_preview', (
    tester,
  ) async {
    final host = await _Host.open(tester);
    host.client.original = () async => Stream.value([1, 2, 3]);
    await host.show();
    await host.pinch(from: 20, to: 130);
    await decode(tester);
    expect(
      find.text('Full detail isn’t available for this photo'),
      findsOneWidget,
    );
    expect(find.text('Could not display preview'), findsNothing);
    await host.doubleTap();
    await host.pinch(from: 20, to: 130);
    expect(host.client.requests, hasLength(2), reason: 'asked for once');
  });

  testWidgets('original_denied_retires_the_photo', (tester) async {
    final host = await _Host.open(tester);
    host.client.original = () async => throw const StubeProblem(
      type: 'urn:stube:problem:forbidden',
      title: 'No access',
      status: 403,
    );
    await host.show();
    await host.pinch(from: 20, to: 130);
    await tester.pump();
    expect(host.denied, 1);
    await tester.pumpAndSettle();
    expect(find.byType(Image), findsNothing);
    expect(find.text('Library'), findsOneWidget);
  });

  testWidgets('original_is_dropped_when_access_ends', (tester) async {
    final host = await _Host.open(tester);
    host.client.original = () async => Stream.value(host.client.photo);
    await host.show();
    await host.pinch(from: 20, to: 130);
    await decode(tester);
    expect(host.original, findsOneWidget);
    host.sessionActive = false;
    host.ownership.value++;
    await tester.pump();
    await tester.pump();
    expect(find.byType(RawImage, skipOffstage: false), findsNothing);
    final cache = PaintingBinding.instance.imageCache;
    expect(cache.currentSize, 0);
    expect(cache.liveImageCount, 0);
    await tester.pump(const Duration(seconds: 1));
  });

  testWidgets('plus_and_minus_zoom_the_focused_photo', (tester) async {
    final host = await focusedPhoto(tester);
    host.client.original = () async => Stream.value(host.client.photo);
    Future<void> press(LogicalKeyboardKey key, String character) async {
      await tester.sendKeyEvent(key, character: character);
      await tester.pump();
    }

    await press(LogicalKeyboardKey.equal, '+');
    expect(host.scale, closeTo(1.5, .01));
    expect(host.client.requests, hasLength(1));
    await press(LogicalKeyboardKey.equal, '+');
    expect(host.scale, closeTo(2.25, .01));
    expect(host.client.requests, hasLength(2));
    await press(LogicalKeyboardKey.minus, '-');
    await press(LogicalKeyboardKey.minus, '-');
    expect(host.scale, 1);
  });

  testWidgets('photos_library_still_reset_button_restores_1x', (tester) async {
    final semantics = tester.ensureSemantics();
    final host = await _Host.open(tester);
    await host.show();
    await host.zoomIn();
    expect(
      tester.getSemantics(host.reset),
      matchesSemantics(
        isButton: true,
        hasTapAction: true,
        hasFocusAction: true,
        isFocusable: true,
        hasEnabledState: true,
        isEnabled: true,
        tooltip: 'Reset zoom',
      ),
    );
    await tester.tap(host.reset);
    await tester.pump();
    expect(host.scale, 1);
    await host.zoomIn();
    tester.binding.renderViews.first.owner!.semanticsOwner!.performAction(
      tester.getSemantics(host.reset).id,
      SemanticsAction.tap,
    );
    await tester.pump();
    expect(host.scale, 1, reason: 'the semantics tap works too');
    semantics.dispose();
  });

  testWidgets(
    'photos_library_still_reset_control_absent_at_1x_and_announced_when_zoomed',
    (tester) async {
      final semantics = tester.ensureSemantics();
      final host = await _Host.open(tester);
      await host.show();
      host.said();
      expect(host.said(), isEmpty);
      await host.zoomIn();
      expect(host.reset, findsOneWidget);
      expect(host.said(), [_zoomedSaid], reason: 'announced once on appearing');
      host.client.original = () async => Stream.value(host.client.photo);
      await host.pinch(from: 20, to: 100);
      await tester.drag(host.image, const Offset(-40, 0));
      await tester.pump();
      expect(host.said(), isEmpty, reason: 'zooming further says nothing more');
      await host.doubleTap();
      expect(find.byTooltip('Reset zoom'), findsNothing);
      expect(host.said(), isEmpty, reason: 'leaving zoom announces nothing');
      await host.zoomIn();
      expect(host.said(), [_zoomedSaid], reason: 'once per appearance');
      semantics.dispose();
    },
  );

  testWidgets(
    'photos_library_still_zoomed_drag_pans_without_navigating_or_requesting',
    (tester) async {
      final host = await _Host.open(tester);
      await host.show();
      final shown = tester.widget<Image>(host.image).image;
      await host.pinch(from: 20, to: 40);
      await tester.fling(host.image, const Offset(-200, 0), 1200);
      await tester.pump();
      expect(find.text('Photo 2 of 3'), findsOneWidget, reason: 'no move');
      await host.pinch(from: 100, to: 5);
      await host.zoomIn();
      final before = host.offset;
      await tester.drag(host.image, const Offset(60, 0));
      await tester.pump();
      expect(host.offset.dx, greaterThan(before.dx), reason: 'it panned');
      await tester.fling(host.image, const Offset(-200, 40), 1200);
      await tester.pump();
      expect(host.offset.dx, lessThan(before.dx));
      expect(find.text('Photo 2 of 3'), findsOneWidget, reason: 'no move');
      expect(host.client.requests, hasLength(1));
      expect(tester.widget<Image>(host.image).image, same(shown));
      await host.doubleTap();
      await tester.fling(host.image, const Offset(-300, 0), 1200);
      await tester.pump();
      expect(host.client.requests, hasLength(2), reason: 'a swipe at 1x moves');
    },
  );

  testWidgets('photos_library_still_denied_while_zoomed_clears_image', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final host = await _Host.open(tester);
    await host.show();
    await host.zoomIn();
    final cache = PaintingBinding.instance.imageCache;
    expect(cache.currentSize, greaterThan(0));
    expect(host.reset, findsOneWidget);
    host.sessionActive = false;
    host.ownership.value++;
    await tester.pump();
    expect(find.byType(Image, skipOffstage: false), findsNothing);
    expect(find.byType(RawImage, skipOffstage: false), findsNothing);
    expect(host.reset, findsNothing, reason: 'the first revoked frame');
    expect(
      find.bySemanticsLabel(RegExp('Photo preview|Reset zoom')),
      findsNothing,
    );
    expect(cache.currentSize, 0);
    expect(cache.liveImageCount, 0);
    await tester.pump(const Duration(seconds: 1));
    semantics.dispose();
  });

  testWidgets(
    'photos_library_still_lone_still_denied_while_zoomed_gates_the_bar',
    (tester) async {
      final semantics = tester.ensureSemantics();
      final host = await _Host.open(tester, lone: true);
      await host.show();
      await host.zoomIn();
      expect(host.reset, findsOneWidget);
      expect(find.byTooltip('Reset zoom'), findsOneWidget);
      final gate = find.ancestor(
        of: host.reset,
        matching: find.byType(PhotosLibraryPreviewPaintGate),
      );
      expect(gate, findsOneWidget, reason: 'the bar sits behind its own gate');
      expect(
        tester
            .renderObject<PhotosLibraryPreviewPaintGateRenderObject>(gate)
            .paintSuppressed,
        isFalse,
        reason: 'shown while the session is active',
      );
      host.sessionActive = false;
      host.ownership.value++;
      await tester.pump();
      expect(gate, findsNothing, reason: 'the bar left with the image');
      expect(host.reset, findsNothing, reason: 'the first revoked frame');
      expect(
        find.byIcon(Icons.zoom_out_map, skipOffstage: false),
        findsNothing,
      );
      expect(
        find.bySemanticsLabel(RegExp('Photo preview|Reset zoom')),
        findsNothing,
      );
      expect(find.byType(RawImage, skipOffstage: false), findsNothing);
      await tester.pump(const Duration(seconds: 1));
      semantics.dispose();
    },
  );

  testWidgets('photos_library_still_double_tap_zoom_and_reset', (tester) async {
    final host = await _Host.open(tester);
    await host.show();
    await host.doubleTap();
    expect(host.scale, 2);
    expect(host.reset, findsOneWidget);
    await host.doubleTap();
    expect(host.scale, 1);
    expect(host.offset, Offset.zero);
    expect(host.reset, findsNothing);
  });

  testWidgets(
    'photos_library_still_reset_leaving_zoom_moves_focus_only_when_reset_was_focused',
    (tester) async {
      final host = await _Host.open(tester);
      await host.show();
      Future<void> leave(Future<void> Function() how) async {
        await host.zoomIn();
        host.focus(host.reset);
        await tester.pump();
        expect(host.hasFocus(host.reset), isTrue);
        await how();
        expect(host.reset, findsNothing);
        expect(host.hasFocus(host.stop), isTrue, reason: 'focus follows Reset');
      }

      await leave(() async {
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await tester.pump();
      });
      await leave(host.doubleTap);
      await leave(() => host.pinch(from: 100, to: 5));
      for (final held in [host.back, host.previous, host.next]) {
        await host.zoomIn();
        host.focus(held);
        await tester.pump();
        await host.doubleTap();
        expect(host.reset, findsNothing);
        expect(host.hasFocus(held), isTrue, reason: 'focus stays put');
      }
    },
  );

  testWidgets('photos_library_still_zoom_to_2x_never_requests_original', (
    tester,
  ) async {
    final host = await _Host.open(tester);
    await host.show();
    final first = host.client.requests.single;
    expect(first, endsWith(' preview revision-2'));
    await host.pinch(from: 20, to: 60);
    expect(host.scale, inExclusiveRange(1, 2));
    await tester.drag(host.image, const Offset(-60, -30));
    await host.doubleTap();
    await host.doubleTap();
    await tester.tap(host.reset, warnIfMissed: false);
    await tester.pump();
    expect(host.client.requests, [first], reason: 'zoom requests nothing');
  });

  testWidgets('photos_library_still_navigation_resets_zoom', (tester) async {
    final host = await _Host.open(tester);
    await host.show();
    await host.zoomIn();
    for (final control in [host.next, host.previous]) {
      await tester.tap(control);
      await host.show();
      expect(host.scale, 1, reason: 'the new still opens at 1x');
      expect(host.reset, findsNothing);
      await host.zoomIn();
    }
    expect(host.client.requests, hasLength(3));
  });

  testWidgets(
    'photos_library_still_lone_still_reset_appearing_and_leaving_never_moves_the_image',
    (tester) async {
      final host = await _Host.open(tester, lone: true);
      await host.show();
      await tester.pumpAndSettle();
      final frames = <String>[];
      Rect measured(String frame) {
        final rect = tester.getRect(host.surface);
        final raw = tester.widget<RawImage>(
          find.descendant(of: host.surface, matching: find.byType(RawImage)),
        );
        frames.add(
          '$frame: surface $rect, decoded ${raw.image?.width}x${raw.image?.height}',
        );
        expect(raw.image, isNotNull, reason: '$frame: decoded image');
        expect(raw.image!.width, greaterThan(0), reason: frames.join('\n'));
        expect(raw.image!.height, greaterThan(0), reason: frames.join('\n'));
        expect(rect.width, greaterThan(0), reason: frames.join('\n'));
        expect(rect.height, greaterThan(0), reason: frames.join('\n'));
        expect(
          tester.getRect(host.image).isEmpty,
          isFalse,
          reason: frames.join('\n'),
        );
        return rect;
      }

      final surface = measured('before zoom');
      final resting = tester.getRect(host.image);
      final corner = surface.topLeft + const Offset(6, 6);
      await host.doubleTap(corner);
      expect(host.scale, 2);
      expect(host.reset, findsOneWidget);
      expect(
        measured('Reset shown'),
        surface,
        reason: 'Reset moves nothing\n${frames.join('\n')}',
      );
      final zoomed = tester.getRect(host.image);
      expect(zoomed.left, lessThanOrEqualTo(surface.left + 0.01));
      expect(zoomed.top, lessThanOrEqualTo(surface.top + 0.01));
      expect(zoomed.right, greaterThanOrEqualTo(surface.right - 0.01));
      expect(zoomed.bottom, greaterThanOrEqualTo(surface.bottom - 0.01));
      final held = zoomed.topLeft + (corner - resting.topLeft) * 2;
      expect((held - corner).distance, lessThan(1), reason: 'the focal point');
      await tester.tap(host.reset);
      await tester.pump();
      expect(host.scale, 1);
      expect(measured('after Reset'), surface, reason: frames.join('\n'));
      expect(tester.getRect(host.image), resting, reason: 'no jump on Reset');
    },
  );
}
