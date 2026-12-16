import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_still_preview.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

PhotosTimelineBucketItem _item(int n) => PhotosTimelineBucketItem.fromJson({
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id':
      'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-'
      '${n.toString().padLeft(12, '0')}',
  'kind': 'photo',
  'taken_local': '2026-04-05T23:30:00',
  'thumb_v': 'revision-$n',
});

final _png = base64.decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

class _Session extends Fake implements AccountSession {}

/// One preview call: answered by the test, or cancelled by the viewer.
class _Call {
  _Call(this.id, this.transfer);
  final String id;
  final ThumbnailTransfer? transfer;
  final reply = Completer<Stream<List<int>>>();
  bool get inFlight => !reply.isCompleted && !(transfer?.isCancelled ?? false);
}

class _Client extends Fake implements OwnerAlbumContentsClient {
  final calls = <_Call>[];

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
    expect(variant, 'preview', reason: 'only the preview rendition is read');
    final call = _Call(assetId, transfer);
    calls.add(call);
    return call.reply.future;
  }

  List<String> get requested => [for (final call in calls) call.id];
  int get inFlight => calls.where((call) => call.inFlight).length;

  void body(PhotosTimelineBucketItem item) => calls
      .lastWhere((call) => call.id == item.id && !call.reply.isCompleted)
      .reply
      .complete(Stream.value(Uint8List.fromList(_png)));

  /// Superseded calls still answering 429, as a transport that ignores its abort.
  void lateRateLimits() {
    for (final call in calls.where((c) => c.transfer!.isCancelled)) {
      call.reply.completeError(
        const StubeProblem(
          type: 'urn:stube:problem:rate-limited',
          title: 'Slow down',
          status: 429,
          retryAfter: Duration(seconds: 30),
        ),
      );
    }
  }
}

/// A viewer whose item the test moves by rebuilding it, as the Library does.
class _Host {
  _Host(this._tester);

  final WidgetTester _tester;
  final client = _Client();
  final current = ValueNotifier<PhotosTimelineBucketItem?>(null);
  final ownership = ValueNotifier<int>(0);
  final retryAfters = <DateTime>[];

  Future<void> open(PhotosTimelineBucketItem first) async {
    await _tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: const Scaffold(body: Text('Library')),
      ),
    );
    await push(first);
  }

  Future<void> push(PhotosTimelineBucketItem first) async {
    current.value = first;
    final route = MaterialPageRoute<void>(
      builder: (_) => ValueListenableBuilder<PhotosTimelineBucketItem?>(
        valueListenable: current,
        builder: (_, item, _) => PhotosLibraryStillPreview(
          session: _Session(),
          item: item!,
          isSessionActive: (_) => true,
          isCurrent: () => current.value == item,
          ownershipChanges: ownership,
          createClient: ({required session, required isCurrent}) => client,
          onAssetDenied: () => ownership.value++,
          onReauthenticationRequired: () {},
          retryDeadline: () => null,
          onRetryAfter: retryAfters.add,
        ),
      ),
    );
    unawaited(
      _tester.state<NavigatorState>(find.byType(Navigator)).push<void>(route),
    );
    await _tester.pump();
    await _tester.pump(const Duration(milliseconds: 400));
  }

  Future<void> moveTo(PhotosTimelineBucketItem item) async {
    current.value = item;
    await _tester.pump();
  }

  /// Answers [item]'s held call and builds the decoded image.
  Future<ImageProvider> show(PhotosTimelineBucketItem item) async {
    client.body(item);
    await _tester.pump();
    await _tester.pump();
    final image = find.byType(Image);
    final provider = _tester.widget<Image>(image).image;
    final decoded = Completer<void>();
    final stream = provider.resolve(
      createLocalImageConfiguration(_tester.element(image)),
    );
    final listener = ImageStreamListener(
      (_, _) => decoded.isCompleted ? null : decoded.complete(),
      onError: (error, _) => decoded.completeError(error),
    );
    stream.addListener(listener);
    for (var i = 0; i < 20 && !decoded.isCompleted; i++) {
      await _tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await _tester.pump(const Duration(milliseconds: 50));
    }
    await decoded.future;
    stream.removeListener(listener);
    await _tester.pump();
    return provider;
  }

  void dispose() {
    current.dispose();
    ownership.dispose();
  }
}

ImageCache get _cache => PaintingBinding.instance.imageCache;

void main() {
  final a = _item(1);
  final b = _item(2);
  final c = _item(3);
  late _Host host;

  Future<_Host> open(WidgetTester tester) async {
    _cache
      ..clear()
      ..clearLiveImages();
    host = _Host(tester);
    addTearDown(host.dispose);
    await host.open(a);
    return host;
  }

  testWidgets('photos_library_still_move_keeps_one_request_in_flight', (
    tester,
  ) async {
    await open(tester);
    expect(host.client.inFlight, 1);
    await host.moveTo(b);
    await host.moveTo(c);
    await host.moveTo(a);
    await host.moveTo(c);
    expect(host.client.requested, [a.id, b.id, c.id, a.id, c.id]);
    expect(host.client.inFlight, 1, reason: 'each move cancels the last call');
    expect(
      [for (final call in host.client.calls) call.transfer!.isCancelled],
      [true, true, true, true, false],
    );
    expect(tester.takeAnnouncements(), isEmpty);
    host.client.lateRateLimits();
    await tester.pump();
    await tester.pump();
    expect(host.retryAfters, isEmpty, reason: 'a superseded 429 is inert');
    expect(tester.takeAnnouncements(), isEmpty);
    expect(find.byType(StubeLoading), findsOneWidget, reason: 'C still loads');
    expect(host.client.inFlight, 1);
    await host.show(c);
    expect(host.client.inFlight, 0);
    expect(find.byType(Image), findsOneWidget);
  });

  testWidgets('photos_library_still_move_does_not_prefetch', (tester) async {
    await open(tester);
    await host.show(a);
    await tester.pump(const Duration(seconds: 5));
    expect(host.client.requested, [a.id], reason: 'no neighbor is read ahead');
    await host.moveTo(b);
    expect(host.client.requested, [a.id, b.id]);
    await host.show(b);
    await tester.pump(const Duration(seconds: 5));
    expect(host.client.requested, [a.id, b.id], reason: 'still no read-ahead');
  });

  testWidgets('photos_library_still_move_evicts_previous_decoded_entry', (
    tester,
  ) async {
    await open(tester);
    final first = await host.show(a);
    expect(_cache.containsKey(first), isTrue, reason: 'A is decoded and kept');
    await host.moveTo(b);
    expect(_cache.containsKey(first), isFalse);
    final second = await host.show(b);
    expect(_cache.containsKey(second), isTrue);
    expect(_cache.containsKey(first), isFalse);
    await host.moveTo(c);
    expect(_cache.containsKey(second), isFalse);
  });

  testWidgets('photos_library_still_zero_completed_entries_while_loading', (
    tester,
  ) async {
    await open(tester);
    await host.show(a);
    expect(_cache.currentSize, 1);
    await host.moveTo(b);
    expect(host.client.inFlight, 1, reason: 'only the in-flight body is live');
    expect(find.byType(Image), findsNothing);
    expect(_cache.currentSize, 0);
    expect(_cache.liveImageCount, 0);
    expect(_cache.pendingImageCount, 0);
  });

  testWidgets('photos_library_still_denial_and_disposal_drop_memory_to_zero', (
    tester,
  ) async {
    await open(tester);
    final denied = await host.show(a);
    expect(_cache.containsKey(denied), isTrue);
    host.ownership.value++;
    await tester.pumpAndSettle();
    expect(find.text('Still preview'), findsNothing);
    expect(_cache.containsKey(denied), isFalse);
    expect(_cache.currentSize, 0);
    expect(_cache.liveImageCount, 0);

    await host.push(b);
    final left = await host.show(b);
    expect(_cache.containsKey(left), isTrue);
    await tester.tap(find.byTooltip('Back to Library'));
    await tester.pumpAndSettle();
    expect(_cache.containsKey(left), isFalse);
    expect(_cache.currentSize, 0);
    expect(_cache.liveImageCount, 0);
  });

  testWidgets('photos_library_still_is_memory_only', (tester) async {
    final scratch = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-still-memory'),
    ))!;
    addTearDown(() => tester.runAsync(() => scratch.delete(recursive: true)));
    final io = _RecordingIO();
    final channels = <String>[];
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.allMessagesHandler = (channel, handler, message) async {
      channels.add(channel);
      return handler?.call(message);
    };
    addTearDown(() => messenger.allMessagesHandler = null);
    bool plugin(String name) => !name.startsWith('flutter/');

    await IOOverrides.runWithIOOverrides(() async {
      // Positive control: the recorders see a file write and a plugin message.
      final control = '${scratch.path}/control';
      File(control).writeAsBytesSync(const [1]);
      await messenger.send('stube/control', null);
      expect(io.created, contains('file $control'));
      expect(channels.where(plugin), ['stube/control']);
      io.created.clear();
      channels.clear();

      await open(tester);
      await host.show(a);
      await host.moveTo(b);
      await host.show(b);
      await tester.tap(find.byTooltip('Back to Library'));
      await tester.pumpAndSettle();
    }, io);

    expect(host.client.requested, [a.id, b.id]);
    expect(io.created, isEmpty, reason: 'nothing is written to disk');
    expect(channels.where(plugin), isEmpty, reason: 'no plugin is called');
  });
}

base class _RecordingIO extends IOOverrides {
  final created = <String>[];

  @override
  File createFile(String path) {
    created.add('file $path');
    return super.createFile(path);
  }

  @override
  Directory createDirectory(String path) {
    created.add('directory $path');
    return super.createDirectory(path);
  }

  @override
  Link createLink(String path) {
    created.add('link $path');
    return super.createLink(path);
  }
}
