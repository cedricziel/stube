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

import 'support/app_fixture.dart';
import 'support/jpeg_metadata_fixture.dart';
import 'support/send_copy_fixture.dart';
import 'support/server_preview.dart';

const _assetUuid = '018f0f3e-8b2a-7c11-9a4d-000000000001';
const _thumbnailPath = '/api/photos/v1/assets/$_assetUuid/thumbnail/preview';
const _originalPath = '/api/photos/v1/assets/$_assetUuid/original';

// A 1x1 WebP, the form the server stores thumbnails in.
final _pixel = Uint8List.fromList(
  base64.decode('UklGRhoAAABXRUJQVlA4TA0AAAAvAAAAEAcQERGIiP4HAA=='),
);

/// An original that starts like a JPEG and carries location-looking bytes, so a send that
/// re-encoded or stripped it would differ.
final _original = Uint8List.fromList([
  0xFF,
  0xD8,
  0xFF,
  0xE1,
  ...ascii.encode('Exif\u0000\u0000GPSLatitude=48.1;GPSLongitude=11.5'),
  for (var i = 0; i < 2000; i++) i % 251,
  0xFF,
  0xD9,
]);

final _item = PhotosTimelineBucketItem.fromJson({
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id': 'stube:photos:asset:$_assetUuid',
  'kind': 'photo',
  'taken_local': '2026-04-05T23:30:00',
  'thumb_v': 'revision-1',
});

void main() {
  late Directory work;
  late Directory root;
  late FakeSharer sharer;
  late PhotosSendCopyService service;
  late List<http.BaseRequest> requests;
  late Future<http.StreamedResponse> Function(http.BaseRequest) original;
  var denyPreview = false;
  var active = true;
  var reauthentications = 0;

  setUp(() async {
    work = await Directory.systemTemp.createTemp('photos-send-copy-viewer');
    root = Directory('${work.path}/tmp')..createSync();
    sharer = FakeSharer();
    service = PhotosSendCopyService(
      sharer: sharer,
      tempRoot: () async => root,
      sweepsShareCache: false,
    );
    denyPreview = false;
    requests = [];
    active = true;
    reauthentications = 0;
    original = (_) async => http.StreamedResponse(Stream.value(_original), 200);
  });

  tearDown(() => work.delete(recursive: true));

  http.Client transport() => MockClient.streaming((request, _) async {
    // The viewer's question whether the photo may be passed on: no answer, and not counted.
    if (request.url.path == '/api/v1/authz/check') {
      return http.StreamedResponse(const Stream.empty(), 404);
    }
    requests.add(request);
    if (request.url.path == _originalPath) return original(request);
    if (denyPreview) return http.StreamedResponse(const Stream.empty(), 403);
    return http.StreamedResponse(Stream.value(serverPreview()), 200);
  });

  Future<void> open(
    WidgetTester tester, {
    PhotosSendCopyService? sendCopy,
    bool withSendCopy = true,
  }) async {
    final session = await real(tester, () => sendCopySession(work));
    final client = transport();
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: PhotosLibraryScreen(
            session: session,
            createLoader: (account) => PhotosLibraryMonthLoader(
              readBuckets: () async => PhotosTimelineBucketList.fromJson({
                'buckets': [
                  {'count': 1, 'etag': 'etag-april', 'key': '2026-04'},
                ],
              }),
              readMonth: (_) async => PhotosTimelineBucketContents.fromJson({
                'items': [
                  {
                    'archived': false,
                    'favourite': false,
                    'has_motion': false,
                    'id': _item.id,
                    'kind': 'photo',
                    'taken_local': _item.takenLocal,
                    'thumb_v': _item.thumbV,
                  },
                ],
              }),
              isSessionCurrent: () => active,
              refreshGeneration: () => 1,
            ),
            isSessionActive: (_) => active,
            createThumbnailLoader: (account, _) => PhotosLibraryThumbnailLoader(
              accountKey: account.record.accountId,
              fetch: ({
                required assetId,
                required thumbV,
                required transfer,
                required canSendRequest,
              }) async => Stream<List<int>>.value(_pixel),
            ),
            createPreviewClient: ({required session, required isCurrent}) =>
                OwnerAlbumContentsClient(
                  session: session,
                  httpClient: client,
                  isCurrent: () => active && isCurrent(),
                  onAuthenticationFailure: (_) async {},
                  endSessionOnAuthenticationFailure: false,
                ),
            sendCopy: withSendCopy ? (sendCopy ?? service) : null,
            onReauthenticate: () => reauthentications++,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(ValueKey('photos-library-item-${_item.id}')));
    await settleOrFail(
      tester,
      done: () =>
          find.byType(PhotosLibraryStillPreview).evaluate().isNotEmpty &&
          find.byType(StubeLoading).evaluate().isEmpty,
      what: 'the still preview to show its image',
    );
  }

  int originalRequests() =>
      requests.where((r) => r.url.path == _originalPath).length;

  Future<void> choose(WidgetTester tester) async {
    await tester.tap(find.byTooltip('Send copy'));
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('photos-send-copy-confirm')));
    await tester.pump();
  }

  final warning = find.textContaining('where and when the photo was taken');

  Future<void> selectPreview(WidgetTester tester) async {
    await open(tester);
    await tester.tap(find.byTooltip('Send copy'));
    await tester.pump();
    await tester.tap(find.text('Preview'));
    await tester.pumpAndSettle();
    expect(find.textContaining('screen-sized'), findsOneWidget);
    expect(find.text('Remove metadata (JPEG only)'), findsNothing);
    expect(originalRequests(), 0);
    expect(requests.where((r) => r.url.path == _thumbnailPath), hasLength(1));
  }

  testWidgets('send_preview_only_after_confirming', (tester) async {
    await selectPreview(tester);
    await tester.tap(find.text('Choose where to send'));
    await settleOrFail(
      tester,
      done: () =>
          sharer.shared.isNotEmpty &&
          !File(sharer.shared.single.file.path).existsSync(),
      what: 'preview cleanup',
    );
    expect(sharer.shared.single.bytes, serverPreview());
    expect(sharer.shared.single.file.name, 'Photo.jpg');
    expect(sharer.shared.single.file.mimeType, 'image/jpeg');
    expect(requests.last.url.path, _thumbnailPath);
    expect(requests.last.headers['authorization'], 'Bearer $accessToken');
    expect(requests.where((r) => r.url.path == _thumbnailPath), hasLength(2));
    expect(originalRequests(), 0);
  });

  testWidgets('send_preview_denied', (tester) async {
    await selectPreview(tester);
    denyPreview = true;
    await tester.tap(find.text('Choose where to send'));
    await settleOrFail(
      tester,
      done: () =>
          find.textContaining('Nothing was shared.').evaluate().isNotEmpty,
      what: 'preview refusal',
    );
    expect(sharer.shared, isEmpty);
    expect(originalRequests(), 0);
  });

  testWidgets('send_preview_cancel', (tester) async {
    await selectPreview(tester);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Send copy'));
    await tester.pump();
    expect(find.textContaining('original file, unchanged'), findsOneWidget);
    expect(requests.where((r) => r.url.path == _thumbnailPath), hasLength(1));
    expect(originalRequests(), 0);
    expect(sharer.shared, isEmpty);
  });

  testWidgets('viewer_without_a_send_copy_service_has_no_send_copy_action', (
    tester,
  ) async {
    await open(tester, withSendCopy: false);
    await tester.pumpAndSettle();

    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
    expect(find.byTooltip('Send copy'), findsNothing);
  });

  testWidgets(
    'send_copy_shows_the_location_warning_before_any_original_is_fetched',
    (tester) async {
      await open(tester);

      await tester.tap(find.byTooltip('Send copy'));
      await tester.pump();

      expect(warning, findsOneWidget);
      expect(find.textContaining('original file, unchanged'), findsOneWidget);
      expect(originalRequests(), 0);
      expect(sharer.shared, isEmpty);
      // The action is not offered a second time while the question is open.
      expect(
        tester
            .widget<IconButton>(
              find.byKey(const ValueKey('photos-library-still-send-copy')),
            )
            .onPressed,
        isNull,
      );

      await tester.tap(find.byKey(const ValueKey('photos-send-copy-back')));
      await tester.pump();

      expect(warning, findsNothing);
      expect(originalRequests(), 0);
      expect(sharer.shared, isEmpty);
    },
  );

  testWidgets(
    'send_copy_after_agreeing_shares_the_original_bytes_and_cleans_up',
    (tester) async {
      await open(tester);

      await choose(tester);
      await settleOrFail(
        tester,
        done: () => sharer.shared.isNotEmpty,
        what: 'the share sheet to open',
      );
      await settleOrFail(
        tester,
        done: () => find
            .byKey(const ValueKey('photos-send-copy-panel'))
            .evaluate()
            .isEmpty,
        what: 'the send to end',
      );

      final offered = sharer.shared.single;
      expect(offered.bytes, _original);
      expect(offered.file.mimeType, 'image/jpeg');
      expect(File(offered.file.path).existsSync(), isFalse);
      expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
      expect(originalRequests(), 1);
      final fetched = requests.firstWhere((r) => r.url.path == _originalPath);
      expect(fetched.headers['authorization'], 'Bearer $accessToken');
      expect(fetched.url.queryParameters, isEmpty);
      expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
      expect(
        find.byKey(const ValueKey('photos-send-copy-dismiss')),
        findsNothing,
      );
    },
  );

  testWidgets(
    'send_copy_cancel_while_preparing_shares_nothing_and_deletes_the_file',
    (tester) async {
      final body = StreamController<List<int>>();
      original = (_) async => http.StreamedResponse(body.stream, 200);
      addTearDown(() => unawaited(body.close()));
      await open(tester);

      await choose(tester);
      body.add(_original.sublist(0, 500));
      await settleOrFail(
        tester,
        done: () => originalRequests() == 1,
        what: 'the original to be requested',
      );
      expect(find.text('Preparing a copy of the original'), findsOneWidget);

      await tester.tap(find.byKey(const ValueKey('photos-send-copy-cancel')));
      await settleOrFail(
        tester,
        done: () =>
            !Directory('${root.path}/stube-send-copy').existsSync() ||
            Directory('${root.path}/stube-send-copy').listSync().isEmpty,
        what: 'the partial file to be deleted',
      );

      expect(find.text('Preparing a copy of the original'), findsNothing);
      expect(sharer.shared, isEmpty);
      expect(find.byTooltip('Send copy'), findsOneWidget);
    },
  );

  testWidgets('send_copy_failure_says_so_and_never_sends_a_smaller_rendition', (
    tester,
  ) async {
    original = (_) async => http.StreamedResponse(
      Stream.value(
        utf8.encode(
          '{"type":"urn:stube:problem:internal","title":"x","status":500}',
        ),
      ),
      500,
      headers: {'content-type': 'application/problem+json'},
    );
    await open(tester);
    final thumbnailsBefore = requests
        .where((r) => r.url.path == _thumbnailPath)
        .length;

    await choose(tester);
    await settleOrFail(
      tester,
      done: () => find
          .byKey(const ValueKey('photos-send-copy-dismiss'))
          .evaluate()
          .isNotEmpty,
      what: 'the failure to show',
    );

    expect(find.textContaining('Nothing was shared'), findsOneWidget);
    expect(sharer.shared, isEmpty);
    expect(originalRequests(), 1);
    expect(
      requests.where((r) => r.url.path == _thumbnailPath).length,
      thumbnailsBefore,
    );

    await tester.tap(find.byKey(const ValueKey('photos-send-copy-dismiss')));
    await tester.pump();
    expect(find.textContaining('Nothing was shared'), findsNothing);
  });

  testWidgets(
    'send_copy_for_an_original_that_is_gone_keeps_the_viewer_and_says_so',
    (tester) async {
      original = (_) async => http.StreamedResponse(
        Stream.value(
          utf8.encode(
            '{"type":"urn:stube:problem:not-found","title":"x","status":404}',
          ),
        ),
        404,
        headers: {'content-type': 'application/problem+json'},
      );
      await open(tester);

      await choose(tester);
      await settleOrFail(
        tester,
        done: () => find
            .textContaining('not available right now')
            .evaluate()
            .isNotEmpty,
        what: 'the unavailable message',
      );

      expect(sharer.shared, isEmpty);
      expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
    },
  );

  testWidgets(
    'send_copy_sign_in_required_leaves_the_viewer_and_asks_to_sign_in',
    (tester) async {
      original = (_) async => http.StreamedResponse(
        Stream.value(
          utf8.encode(
            '{"type":"urn:stube:problem:unauthenticated","title":"x","status":401}',
          ),
        ),
        401,
        headers: {'content-type': 'application/problem+json'},
      );
      await open(tester);

      await choose(tester);
      await settleOrFail(
        tester,
        done: () => find.byType(PhotosLibraryStillPreview).evaluate().isEmpty,
        what: 'the viewer to close',
      );

      expect(sharer.shared, isEmpty);
      expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
    },
  );

  testWidgets(
    'send_copy_leaving_the_viewer_while_preparing_shares_nothing_and_deletes_the_file',
    (tester) async {
      final body = StreamController<List<int>>();
      original = (_) async => http.StreamedResponse(body.stream, 200);
      addTearDown(() => unawaited(body.close()));
      await open(tester);
      await choose(tester);
      body.add(_original.sublist(0, 500));
      await settleOrFail(
        tester,
        done: () => originalRequests() == 1,
        what: 'the original to be requested',
      );

      await tester.tap(find.byTooltip('Back to Library'));
      await tester.pumpAndSettle();
      body.add(_original.sublist(500));
      unawaited(body.close());
      await elapse(tester);

      expect(find.byType(PhotosLibraryStillPreview), findsNothing);
      expect(sharer.shared, isEmpty);
      expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
    },
  );

  testWidgets(
    'send_copy_account_change_while_preparing_shares_nothing_and_deletes_the_file',
    (tester) async {
      final body = StreamController<List<int>>();
      original = (_) async => http.StreamedResponse(body.stream, 200);
      addTearDown(() => unawaited(body.close()));
      await open(tester);
      await choose(tester);
      body.add(_original.sublist(0, 500));
      await settleOrFail(
        tester,
        done: () => originalRequests() == 1,
        what: 'the original to be requested',
      );

      active = false;
      body.add(_original.sublist(500));
      unawaited(body.close());
      await elapse(tester);

      expect(sharer.shared, isEmpty);
      expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
    },
  );

  testWidgets(
    'send_copy_dismissed_sheet_leaves_nothing_behind_and_no_message',
    (tester) async {
      sharer.outcome = PhotosCopyShareOutcome.dismissed;
      await open(tester);

      await choose(tester);
      await settleOrFail(
        tester,
        done: () =>
            sharer.shared.isNotEmpty &&
            find
                .byKey(const ValueKey('photos-send-copy-panel'))
                .evaluate()
                .isEmpty,
        what: 'the sheet to close',
      );

      expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
      expect(find.textContaining('Nothing was shared'), findsNothing);
    },
  );

  testWidgets(
    'send_copy_removes_a_leftover_from_an_earlier_run_before_preparing_a_copy',
    (tester) async {
      final stale = Directory('${root.path}/stube-send-copy/left-behind')
        ..createSync(recursive: true);
      File('${stale.path}/Photo.jpg').writeAsBytesSync([1, 2, 3]);
      await real(
        tester,
        () => Future<void>.delayed(const Duration(milliseconds: 20)),
      );
      await open(
        tester,
        sendCopy: _EagerSweep(sharer: sharer, root: root),
      );
      expect(
        stale.existsSync(),
        isTrue,
        reason: 'opening the viewer touches no storage',
      );

      await choose(tester);
      await settleOrFail(
        tester,
        done: () => sharer.shared.isNotEmpty,
        what: 'the sheet to open',
      );

      expect(stale.existsSync(), isFalse);
    },
  );

  group('remove metadata', () {
    final remove = find.byKey(
      const ValueKey('photos-send-copy-remove-metadata'),
    );

    Future<void> ask(WidgetTester tester) async {
      await tester.tap(find.byTooltip('Send copy'));
      await tester.pump();
    }

    Future<void> confirm(WidgetTester tester) async {
      await tester.tap(find.byKey(const ValueKey('photos-send-copy-confirm')));
      await tester.pump();
    }

    testWidgets(
      'the choice is labelled JPEG only, off, and the question stays as before',
      (tester) async {
        await open(tester);

        await ask(tester);

        expect(remove, findsOneWidget);
        expect(find.text('Remove metadata (JPEG only)'), findsOneWidget);
        expect(tester.widget<StubeSwitchTile>(remove).value, isFalse);
        expect(
          find.textContaining('sends the original file, unchanged'),
          findsOneWidget,
        );
        expect(
          find.text(const EnglishSendCopyWords().sendCleaned),
          findsNothing,
        );
        expect(originalRequests(), 0);
      },
    );

    testWidgets(
      'on a small screen at a large text size the explanation scrolls to the buttons',
      (tester) async {
        tester.view.physicalSize = const Size(320, 480);
        tester.view.devicePixelRatio = 1;
        tester.platformDispatcher.textScaleFactorTestValue = 2;
        addTearDown(tester.view.reset);
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        await open(tester);
        await ask(tester);

        await tester.ensureVisible(remove);
        // The row is taller than the screen at this size, so its centre is out of reach.
        await tester.tapAt(tester.getTopLeft(remove) + const Offset(24, 24));
        await tester.pump();
        expect(tester.widget<StubeSwitchTile>(remove).value, isTrue);

        final confirmButton = find.byKey(
          const ValueKey('photos-send-copy-confirm'),
        );
        await tester.ensureVisible(confirmButton);
        await tester.pump();
        expect(confirmButton, findsOneWidget);
        expect(
          tester.getRect(confirmButton).bottom,
          lessThanOrEqualTo(tester.view.physicalSize.height),
          reason: 'the button can be scrolled into view',
        );
        expect(tester.takeException(), isNull, reason: 'nothing overflows');
        expect(
          find.text(const EnglishSendCopyWords().sendCleaned),
          findsOneWidget,
        );
      },
    );

    testWidgets(
      'turning it on says what is removed, what is kept and what stays visible',
      (tester) async {
        await open(tester);
        await ask(tester);

        await tester.tap(remove);
        await tester.pump();

        expect(
          find.text(const EnglishSendCopyWords().sendCleaned),
          findsOneWidget,
        );
        expect(find.text('Preview'), findsNothing);
        for (final word in [
          'where and when it was taken',
          'who took it',
          'camera and its settings',
          'caption or rating',
          'orientation',
          'stays visible',
          'supported JPEG photos only',
          'HEIC',
          'motion clip',
          'depth map',
          'HDR gain map',
          'colour profile',
          'nothing is sent',
        ]) {
          expect(const EnglishSendCopyWords().sendCleaned, contains(word));
        }
        expect(originalRequests(), 0);
        expect(sharer.shared, isEmpty);
      },
    );

    testWidgets(
      'on, a rewritten JPEG without metadata is shared and the original is not',
      (tester) async {
        final source = leaky(jpegBaseline420, orientation: 6);
        original = (_) async =>
            http.StreamedResponse(Stream.value(source), 200);
        await open(tester);
        await ask(tester);
        await tester.tap(remove);
        await tester.pump();

        await confirm(tester);
        await settleOrFail(
          tester,
          done: () => sharer.shared.isNotEmpty,
          what: 'the share sheet to open',
        );
        await settleOrFail(
          tester,
          done: () => find
              .byKey(const ValueKey('photos-send-copy-panel'))
              .evaluate()
              .isEmpty,
          what: 'the send to end',
        );

        final offered = Uint8List.fromList(sharer.shared.single.bytes);
        expect(offered, isNot(source));
        expect(leaks(offered), isEmpty);
        expect(exifOrientationOf(offered), 6);
        expect(originalRequests(), 1);
        expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
      },
    );

    testWidgets(
      'the choice is forgotten: the next send asks again with it off',
      (tester) async {
        await open(tester);
        await ask(tester);
        await tester.tap(remove);
        await tester.pump();
        await tester.tap(find.byKey(const ValueKey('photos-send-copy-back')));
        await tester.pump();

        await ask(tester);

        expect(tester.widget<StubeSwitchTile>(remove).value, isFalse);
      },
    );

    testWidgets('a photo that cannot be rewritten says so and sends nothing', (
      tester,
    ) async {
      await open(tester);
      await ask(tester);
      await tester.tap(remove);
      await tester.pump();

      await confirm(tester);
      // The synthetic original is not a decodable JPEG, so the remover refuses it.
      await settleOrFail(
        tester,
        done: () => find
            .textContaining('Metadata could not be removed')
            .evaluate()
            .isNotEmpty,
        what: 'the refusal to be shown',
      );

      expect(find.textContaining('nothing was shared'), findsOneWidget);
      expect(find.textContaining('Turn off "Remove metadata"'), findsOneWidget);
      expect(
        find.textContaining('supported JPEG photos only'),
        findsOneWidget,
        reason: 'the failure says why, not only that',
      );
      expect(sharer.shared, isEmpty);
      expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
    });

    testWidgets('saving to the device offers no such choice', (tester) async {
      final saving = PhotosSendCopyService(
        sharer: sharer,
        saver: FakeSaver(),
        tempRoot: () async => root,
        sweepsShareCache: false,
      );
      await open(tester, sendCopy: saving);

      await tester.tap(find.byTooltip('Save to phone'));
      await tester.pump();

      expect(remove, findsNothing);
    });
  });

  group('save to device', () {
    late FakeSaver saver;
    late PhotosSendCopyService savingService;

    setUp(() {
      saver = FakeSaver();
      savingService = PhotosSendCopyService(
        sharer: sharer,
        saver: saver,
        tempRoot: () async => root,
        sweepsShareCache: false,
      );
    });

    Future<void> chooseSave(WidgetTester tester) async {
      await tester.tap(find.byTooltip('Save to phone'));
      await tester.pump();
      await tester.tap(find.byKey(const ValueKey('photos-send-copy-confirm')));
      await tester.pump();
    }

    Future<void> untilSaved(WidgetTester tester) => settleOrFail(
      tester,
      done: () => find
          .text(const EnglishSendCopyWords().saved(SavedMotion.none))
          .evaluate()
          .isNotEmpty,
      what: 'the save to be reported',
    );

    testWidgets('save_to_device_is_offered_only_where_the_device_can_save', (
      tester,
    ) async {
      await open(tester);

      expect(find.byTooltip('Send copy'), findsOneWidget);
      expect(find.byTooltip('Save to phone'), findsNothing);
    });

    testWidgets('save_to_device_asks_first_then_saves_the_original_unchanged', (
      tester,
    ) async {
      await open(tester, sendCopy: savingService);
      expect(find.byTooltip('Save to phone'), findsOneWidget);

      await tester.tap(find.byTooltip('Save to phone'));
      await tester.pump();

      expect(warning, findsOneWidget);
      expect(
        find.text(
          'Adds the original, unchanged, to your Photos library on this phone. '
          'It can include where and when the photo was taken.',
        ),
        findsOneWidget,
      );
      expect(find.text('Save to phone'), findsOneWidget);
      expect(
        originalRequests(),
        0,
        reason: 'nothing is fetched before agreeing',
      );
      expect(saver.saved, isEmpty);

      await tester.tap(find.byKey(const ValueKey('photos-send-copy-confirm')));
      await tester.pump();
      await untilSaved(tester);

      expect(saver.saved.single.bytes, _original);
      expect(saver.saved.single.file.mimeType, 'image/jpeg');
      expect(sharer.shared, isEmpty);
      expect(originalRequests(), 1);
      expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
      expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);

      await tester.tap(find.byKey(const ValueKey('photos-send-copy-dismiss')));
      await tester.pump();
      expect(
        find.text(const EnglishSendCopyWords().saved(SavedMotion.none)),
        findsNothing,
      );
    });

    testWidgets('save_to_device_again_says_it_adds_another_copy', (
      tester,
    ) async {
      await open(tester, sendCopy: savingService);
      await chooseSave(tester);
      await untilSaved(tester);
      await tester.tap(find.byKey(const ValueKey('photos-send-copy-dismiss')));
      await tester.pump();

      await tester.tap(find.byTooltip('Save to phone'));
      await tester.pump();

      expect(
        find.textContaining('another copy of the original'),
        findsOneWidget,
      );
      expect(find.text('Save again'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('photos-send-copy-confirm')));
      await tester.pump();
      await untilSaved(tester);
      expect(saver.saved, hasLength(2));
    });

    testWidgets('save_to_device_without_permission_says_so_and_saves_nothing', (
      tester,
    ) async {
      saver.failure = PhotosCopySaveFailure.permissionDenied;
      await open(tester, sendCopy: savingService);

      await chooseSave(tester);
      await settleOrFail(
        tester,
        done: () => find
            .byKey(const ValueKey('photos-send-copy-dismiss'))
            .evaluate()
            .isNotEmpty,
        what: 'the refusal to show',
      );

      expect(
        find.textContaining('not allowed to add to your library'),
        findsOneWidget,
      );
      expect(find.textContaining('Nothing was saved'), findsOneWidget);
      expect(
        find.text(const EnglishSendCopyWords().saved(SavedMotion.none)),
        findsNothing,
      );
      expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
      expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
    });

    testWidgets(
      'save_to_device_while_the_device_stores_it_offers_no_cancel_and_no_second_action',
      (tester) async {
        saver.gate = Completer<void>();
        await open(tester, sendCopy: savingService);

        await chooseSave(tester);
        await settleOrFail(
          tester,
          done: () => saver.saved.isNotEmpty,
          what: 'the copy to reach the device',
        );

        expect(find.text('Saving to your Photos library'), findsOneWidget);
        expect(
          find.byKey(const ValueKey('photos-send-copy-cancel')),
          findsNothing,
          reason: 'the device may already have stored it',
        );
        expect(
          find.byKey(const ValueKey('photos-send-copy-dismiss')),
          findsNothing,
        );
        for (final key in const [
          'photos-library-still-save-to-device',
          'photos-library-still-send-copy',
        ]) {
          expect(
            tester.widget<IconButton>(find.byKey(ValueKey(key))).onPressed,
            isNull,
            reason: key,
          );
        }
        expect(find.textContaining('Nothing was saved'), findsNothing);

        saver.gate!.complete();
        await untilSaved(tester);

        expect(saver.saved, hasLength(1));
        expect(find.text('Saving to your Photos library'), findsNothing);
        expect(
          tester
              .widget<IconButton>(
                find.byKey(
                  const ValueKey('photos-library-still-save-to-device'),
                ),
              )
              .onPressed,
          isNotNull,
        );
      },
    );

    testWidgets(
      'save_to_device_leaving_the_viewer_while_storing_says_nothing',
      (tester) async {
        saver.gate = Completer<void>();
        await open(tester, sendCopy: savingService);
        await chooseSave(tester);
        await settleOrFail(
          tester,
          done: () => saver.saved.isNotEmpty,
          what: 'the copy to reach the device',
        );

        await tester.tap(find.byTooltip('Back to Library'));
        await tester.pumpAndSettle();
        saver.gate!.complete();
        await elapse(tester);

        expect(find.byType(PhotosLibraryStillPreview), findsNothing);
        expect(find.textContaining('Nothing was saved'), findsNothing);
        expect(saver.saved, hasLength(1));
        expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
      },
    );

    testWidgets('save_to_device_cancel_while_preparing_saves_nothing', (
      tester,
    ) async {
      final body = StreamController<List<int>>();
      original = (_) async => http.StreamedResponse(body.stream, 200);
      addTearDown(() => unawaited(body.close()));
      await open(tester, sendCopy: savingService);

      await chooseSave(tester);
      body.add(_original.sublist(0, 500));
      await settleOrFail(
        tester,
        done: () => originalRequests() == 1,
        what: 'the original to be requested',
      );
      await tester.tap(find.byKey(const ValueKey('photos-send-copy-cancel')));
      await settleOrFail(
        tester,
        done: () =>
            !Directory('${root.path}/stube-send-copy').existsSync() ||
            Directory('${root.path}/stube-send-copy').listSync().isEmpty,
        what: 'the partial file to be deleted',
      );

      expect(saver.saved, isEmpty);
      expect(
        find.text(const EnglishSendCopyWords().saved(SavedMotion.none)),
        findsNothing,
      );
    });
  });
}

/// A service whose sweep treats every leftover as old, so a test need not wait an hour.
class _EagerSweep extends PhotosSendCopyService {
  _EagerSweep({required super.sharer, required Directory root})
    : super(tempRoot: () async => root, sweepsShareCache: false);

  @override
  Future<void> sweep({Duration age = photosSendCopySweepAge}) =>
      super.sweep(age: Duration.zero);
}
