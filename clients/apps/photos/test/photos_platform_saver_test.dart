import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:stube_photos/stube_photos.dart';

const _file = PhotosCopyFile(
  path: '/synthetic/tmp/Photo.heic',
  name: 'Photo.heic',
  mimeType: 'image/heic',
);

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final calls = <MethodCall>[];

  void answer(Future<Object?> Function(MethodCall call) handler) {
    calls.clear();
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(photosSaveChannel, (call) {
          calls.add(call);
          return handler(call);
        });
  }

  tearDown(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(photosSaveChannel, null);
  });

  test('platform_saver_uses_the_channel_the_native_code_registers', () {
    expect(photosSaveChannel.name, 'dev.stube.photos/save');
  });

  test('platform_saver_passes_the_file_and_nothing_else', () async {
    answer((_) async => null);

    final landed = await const PlatformCopySaver().save(_file);
    expect(landed, PhotosCopySaved.photo);

    expect(calls.single.method, 'save');
    expect(calls.single.arguments, {
      'path': '/synthetic/tmp/Photo.heic',
      'name': 'Photo.heic',
      'mimeType': 'image/heic',
    });
  });

  test('platform_saver_asks_for_access_without_any_read_argument', () async {
    answer((_) async => true);

    final granted = await const PlatformCopySaver().requestAccess();

    expect(granted, isTrue);
    expect(calls.single.method, 'requestAccess');
    expect(calls.single.arguments, isNull);
  });

  test('platform_saver_access_is_false_when_denied_or_missing', () async {
    answer((_) async => false);
    expect(await const PlatformCopySaver().requestAccess(), isFalse);

    answer((_) async => throw PlatformException(code: 'other'));
    expect(await const PlatformCopySaver().requestAccess(), isFalse);

    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(photosSaveChannel, null);
    expect(await const PlatformCopySaver().requestAccess(), isFalse);
  });

  test('platform_saver_maps_every_native_code_to_a_refusal', () async {
    final cases = {
      'permission_denied': PhotosCopySaveFailure.permissionDenied,
      'no_space': PhotosCopySaveFailure.noSpace,
      'unsupported': PhotosCopySaveFailure.unsupported,
      'other': PhotosCopySaveFailure.other,
      'something_new': PhotosCopySaveFailure.other,
    };
    for (final entry in cases.entries) {
      answer((_) async => throw PlatformException(code: entry.key));

      await expectLater(
        const PlatformCopySaver().save(_file),
        throwsA(
          isA<PhotosCopySaveException>().having(
            (e) => e.failure,
            'failure',
            entry.value,
          ),
        ),
        reason: entry.key,
      );
    }
  });

  test('platform_saver_without_a_native_side_is_a_refusal_not_an_unknown', () async {
    // No handler: the channel answers MissingPluginException. Nothing took the call, so
    // nothing can have been stored, and the person is not told to go and check.
    await expectLater(
      const PlatformCopySaver().save(_file),
      throwsA(
        isA<PhotosCopySaveException>().having(
          (e) => e.failure,
          'failure',
          PhotosCopySaveFailure.other,
        ),
      ),
    );
  });

  group('with a motion clip', () {
    const clip = PhotosCopyFile(
      path: '/synthetic/tmp/Motion.mov',
      name: 'Photo.mov',
      mimeType: 'video/quicktime',
    );

    test('an_iphone_gets_one_call_that_carries_both_files', () async {
      answer((_) async => null);

      final landed = await const PlatformCopySaver(pairsLivePhotos: true)
          .save(_file, motion: clip);

      expect(landed, PhotosCopySaved.livePhoto);
      expect(calls.single.arguments, {
        'path': '/synthetic/tmp/Photo.heic',
        'name': 'Photo.heic',
        'mimeType': 'image/heic',
        'motionPath': '/synthetic/tmp/Motion.mov',
        'motionName': 'Photo.mov',
        'motionMimeType': 'video/quicktime',
      });
    });

    test('an_iphone_that_refuses_the_pair_gets_two_files', () async {
      answer((call) async {
        if (call.arguments case {'motionPath': _}) {
          throw PlatformException(code: 'unsupported');
        }
        return null;
      });

      final landed = await const PlatformCopySaver(pairsLivePhotos: true)
          .save(_file, motion: clip);

      expect(landed, PhotosCopySaved.photoAndVideo);
      expect(calls.map((c) => (c.arguments as Map)['name']), [
        'Photo.heic',
        'Photo.heic',
        'Photo.mov',
      ]);
    });

    test(
      'a_device_without_live_photos_saves_the_photo_then_the_video',
      () async {
        answer((_) async => null);

        final landed = await const PlatformCopySaver(pairsLivePhotos: false)
            .save(_file, motion: clip);

        expect(landed, PhotosCopySaved.photoAndVideo);
        expect(calls.map((c) => (c.arguments as Map)['mimeType']), [
          'image/heic',
          'video/quicktime',
        ]);
        expect(
          calls.every((c) => !(c.arguments as Map).containsKey('motionPath')),
          isTrue,
        );
      },
    );

    test('a_video_that_fails_leaves_the_photo_saved_and_says_so', () async {
      answer((call) async {
        if ((call.arguments as Map)['mimeType'] == 'video/quicktime') {
          throw PlatformException(code: 'no_space');
        }
        return null;
      });

      final landed = await const PlatformCopySaver(pairsLivePhotos: false)
          .save(_file, motion: clip);

      expect(landed, PhotosCopySaved.photoOnly);
    });

    test('a_photo_that_fails_is_a_refusal_and_no_video_is_tried', () async {
      answer((_) async => throw PlatformException(code: 'no_space'));

      await expectLater(
        const PlatformCopySaver(pairsLivePhotos: false)
            .save(_file, motion: clip),
        throwsA(isA<PhotosCopySaveException>()),
      );
      expect(calls, hasLength(1));
    });

    test(
      'a_refusal_other_than_unsupported_is_not_retried_as_two_files',
      () async {
        answer((_) async => throw PlatformException(code: 'permission_denied'));

        await expectLater(
          const PlatformCopySaver(pairsLivePhotos: true)
              .save(_file, motion: clip),
          throwsA(isA<PhotosCopySaveException>()),
        );
        expect(calls, hasLength(1));
      },
    );
  });
}
