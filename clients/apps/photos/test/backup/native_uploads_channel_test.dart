// The Dart side of `dev.stube.photos/background_upload` for the calls whose answer matters.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/native_uploads.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel(MethodChannelNativeUploads.channelName);
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  final chunk = NativeChunk(
    session: 'dev.stube.photos.upload.acct.w',
    id: 'c1',
    itemKey: 'k',
    file: 'f',
    url: 'https://home.example.org/u',
    offset: 0,
    length: 1,
    attempt: 0,
    running: false,
    result: null,
  );
  final calls = <MethodCall>[];

  tearDown(() => messenger.setMockMethodCallHandler(channel, null));

  Future<bool> acknowledgeWith(Object? answer) {
    calls.clear();
    messenger.setMockMethodCallHandler(channel, (call) async {
      calls.add(call);
      return answer;
    });
    return MethodChannelNativeUploads().acknowledge(chunk);
  }

  test('an_acknowledge_the_platform_refused_is_false', () async {
    expect(await acknowledgeWith(false), isFalse);
    expect(calls.single.method, 'acknowledge');
    expect(calls.single.arguments, {'session': chunk.session, 'id': 'c1'});
  });

  test('an_acknowledge_the_platform_did_is_true', () async {
    expect(await acknowledgeWith(true), isTrue);
  });

  test('an_acknowledge_with_no_answer_is_not_taken_as_done', () async {
    expect(await acknowledgeWith(null), isFalse);
  });
}
