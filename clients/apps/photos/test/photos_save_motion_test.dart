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

import 'support/send_copy_fixture.dart';

const _assetId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-000000000001';
const _uuid = '018f0f3e-8b2a-7c11-9a4d-000000000001';

Uint8List _jpeg() => Uint8List.fromList([
  0xFF,
  0xD8,
  0xFF,
  0xE1,
  ...ascii.encode('Exif\u0000\u0000GPSLatitude=48.1'),
  for (var i = 0; i < 500; i++) i % 251,
  0xFF,
  0xD9,
]);

Uint8List _clip(String brand) => Uint8List.fromList([
  0,
  0,
  0,
  0x14,
  ...ascii.encode('ftyp$brand'),
  0,
  0,
  0,
  0,
  for (var i = 0; i < 300; i++) i % 199,
]);

void main() {
  late Directory work;
  late Directory root;
  late AccountSession session;
  late FakeSaver saver;
  late PhotosSendCopyService service;
  late List<http.BaseRequest> requests;

  setUp(() async {
    work = await Directory.systemTemp.createTemp('photos-save-motion');
    root = Directory('${work.path}/tmp')..createSync();
    session = await sendCopySession(
      Directory('${work.path}/locks')..createSync(),
    );
    saver = FakeSaver();
    service = PhotosSendCopyService(
      sharer: FakeSharer(),
      saver: saver,
      tempRoot: () async => root,
      sweepsShareCache: false,
      teardownWait: const Duration(milliseconds: 100),
    );
    requests = [];
  });

  tearDown(() => work.delete(recursive: true));

  /// A server that answers the original with [still] and the clip with [clip], or with
  /// [clipStatus] when that is not 200.
  OwnerAlbumContentsClient server({
    List<int>? still,
    List<int>? clip,
    int clipStatus = 200,
  }) => OwnerAlbumContentsClient(
    session: session,
    httpClient: MockClient.streaming((request, _) async {
      requests.add(request);
      if (request.url.path.endsWith('/motion')) {
        if (clipStatus != 200) {
          final type = switch (clipStatus) {
            404 => 'not-found',
            403 => 'forbidden',
            401 => 'unauthenticated',
            _ => 'internal',
          };
          return http.StreamedResponse(
            Stream.value(
              utf8.encode(
                '{"type":"urn:stube:problem:$type","title":"x","status":$clipStatus}',
              ),
            ),
            clipStatus,
            headers: {'content-type': 'application/problem+json'},
          );
        }
        return http.StreamedResponse(
          Stream.value(clip ?? _clip('qt  ')),
          200,
          headers: {
            'content-disposition':
                "attachment; filename*=UTF-8''IMG_0100_motion.mov",
          },
        );
      }
      return http.StreamedResponse(
        Stream.value(still ?? _jpeg()),
        200,
        headers: {
          'content-disposition': "attachment; filename*=UTF-8''IMG_0100.jpg",
        },
      );
    }),
    isCurrent: () => true,
    onAuthenticationFailure: (_) async {},
    endSessionOnAuthenticationFailure: false,
  );

  Future<PhotosSendCopyResult> save(
    OwnerAlbumContentsClient client, {
    bool withMotion = true,
  }) => service.save(
    client: client,
    assetId: _assetId,
    transfer: ThumbnailTransfer(),
    isCurrent: () => true,
    withMotion: withMotion,
  );

  test(
    'save_with_motion_hands_the_saver_the_photo_and_its_clip_unchanged',
    () async {
      final clip = _clip('qt  ');

      final result = await save(server(clip: clip));

      expect(result.status, PhotosSendCopyStatus.saved);
      expect(requests.map((r) => r.url.path), [
        '/api/photos/v1/assets/$_uuid/original',
        '/api/photos/v1/assets/$_uuid/motion',
      ]);
      final added = saver.saved.single;
      expect(added.bytes, _jpeg());
      expect(added.file.name, 'IMG_0100.jpg');
      expect(added.motionBytes, clip);
      expect(added.motion!.name, 'IMG_0100.mov');
      expect(added.motion!.mimeType, 'video/quicktime');
      expect(service.hasSaved(session, _assetId), isTrue);
      expect(
        Directory('${root.path}/stube-send-copy').listSync(),
        isEmpty,
        reason: 'both temporary files are removed',
      );
    },
  );

  test('a_clip_that_is_not_quicktime_is_saved_as_mp4', () async {
    await save(server(clip: _clip('isom')));

    final motion = saver.saved.single.motion!;
    expect(motion.name, 'IMG_0100.mp4');
    expect(motion.mimeType, 'video/mp4');
  });

  test('save_without_motion_never_asks_for_the_clip', () async {
    await save(server(), withMotion: false);

    expect(requests.map((r) => r.url.path), [
      '/api/photos/v1/assets/$_uuid/original',
    ]);
    expect(saver.saved.single.motion, isNull);
  });

  for (final status in [404, 403]) {
    test(
      'a_clip_the_server_refuses_with_${status}_saves_the_photo_alone',
      () async {
        final result = await save(server(clipStatus: status));

        expect(result.status, PhotosSendCopyStatus.savedWithoutMotion);
        final added = saver.saved.single;
        expect(added.bytes, _jpeg());
        expect(added.motion, isNull);
        expect(service.hasSaved(session, _assetId), isTrue);
        expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
      },
    );
  }

  for (final status in [500, 503, 401]) {
    test('a_clip_that_fails_with_${status}_saves_nothing', () async {
      final result = await save(server(clipStatus: status));

      expect(result.status, isNot(PhotosSendCopyStatus.saved));
      expect(result.status, isNot(PhotosSendCopyStatus.savedWithoutMotion));
      expect(saver.saved, isEmpty);
      expect(saver.accessRequests, 0);
      expect(service.hasSaved(session, _assetId), isFalse);
      expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
    });
  }

  test(
    'a_device_without_live_photos_says_it_saved_a_video_beside_the_photo',
    () async {
      saver.landed = PhotosCopySaved.photoAndVideo;

      final result = await save(server());

      expect(result.status, PhotosSendCopyStatus.savedWithVideo);
    },
  );

  test('a_clip_the_device_could_not_store_is_not_called_a_full_save', () async {
    saver.landed = PhotosCopySaved.photoOnly;

    final result = await save(server());

    expect(result.status, PhotosSendCopyStatus.savedWithoutMotion);
    expect(service.hasSaved(session, _assetId), isTrue);
  });

  group('the_controller', () {
    late PhotosSendCopyController controller;

    setUp(() {
      controller = PhotosSendCopyController(
        service: service,
        session: session,
        createClient: ({required session, required isCurrent}) => server(),
        onSignInRequired: () {},
      );
    });

    tearDown(() => controller.dispose());

    Future<void> saveWith({required bool hasMotion}) {
      controller.ask(action: PhotosCopyAction.save, hasMotion: hasMotion);
      return controller.confirm(assetId: _assetId, isCurrent: () => true);
    }

    test('takes_the_clip_along_when_the_photo_has_one', () async {
      await saveWith(hasMotion: true);

      expect(
        controller.notice,
        const EnglishSendCopyWords().saved(SavedMotion.livePhoto),
      );
      expect(saver.saved.single.motion, isNotNull);
    });

    test('takes_nothing_extra_for_a_photo_without_motion', () async {
      await saveWith(hasMotion: false);

      expect(
        controller.notice,
        const EnglishSendCopyWords().saved(SavedMotion.none),
      );
      expect(saver.saved.single.motion, isNull);
      expect(requests, hasLength(1));
    });

    for (final (pairs, words) in [
      (true, ', with its motion as a Live Photo,'),
      (false, ', and its motion as a video,'),
    ]) {
      testWidgets(
        'the_question_says_what_this_device_does_with_the_motion_$pairs',
        (tester) async {
          saver.pairsLivePhotos = pairs;
          controller.ask(action: PhotosCopyAction.save, hasMotion: true);

          await tester.pumpWidget(
            MaterialApp(
              theme: StubeTheme.light(),
              home: Scaffold(
                body: PhotosSendCopyPanel(
                  controller: controller,
                  onConfirm: () {},
                ),
              ),
            ),
          );

          expect(find.textContaining(words), findsOneWidget);
          controller.dismiss();
          controller.ask(action: PhotosCopyAction.save);
          await tester.pump();
          expect(find.textContaining('its motion'), findsNothing);
        },
      );
    }

    testWidgets('the_question_names_the_device_in_two_sentences', (
      tester,
    ) async {
      saver.pairsLivePhotos = true;
      controller.ask(action: PhotosCopyAction.save, hasMotion: true);

      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: Scaffold(
            body: PhotosSendCopyPanel(controller: controller, onConfirm: () {}),
          ),
        ),
      );

      expect(
        find.text(
          'Adds the original, unchanged, with its motion as a Live Photo, '
          'to your Photos library on this iPhone. It can include where and '
          'when the photo was taken.',
        ),
        findsOneWidget,
      );
      expect(find.text('Save to iPhone'), findsOneWidget);
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

    test('says_what_the_device_did_instead', () async {
      saver.landed = PhotosCopySaved.photoAndVideo;
      await saveWith(hasMotion: true);
      expect(
        controller.notice,
        const EnglishSendCopyWords().saved(SavedMotion.video),
      );

      controller.dismiss();
      saver.landed = PhotosCopySaved.photoOnly;
      await saveWith(hasMotion: true);
      expect(
        controller.notice,
        const EnglishSendCopyWords().savedWithoutMotion,
      );
    });
  });
}
