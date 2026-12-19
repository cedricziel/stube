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

    await const PlatformCopySaver().save(_file);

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
}
