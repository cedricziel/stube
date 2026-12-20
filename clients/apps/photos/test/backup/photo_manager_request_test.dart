// The one system prompt, through photo_manager's own channel mocked at the binary messenger:
// it is raised only when `request` runs, and it asks for the media permissions together with
// the media location, never for anything else.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photo_manager/photo_manager.dart' show RequestType;
import 'package:photos/backup/backup_access_request.dart';

const _channel = MethodChannel('com.fluttercandies/photo_manager');

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  late List<MethodCall> calls;

  setUp(() {
    calls = [];
    messenger.setMockMethodCallHandler(_channel, (call) async {
      calls.add(call);
      return 3;
    });
  });
  tearDown(() => messenger.setMockMethodCallHandler(_channel, null));

  test('building_the_requester_prompts_nothing', () {
    const PhotoManagerBackupAccessRequester();

    expect(calls, isEmpty);
  });

  test('request_asks_for_photos_and_videos_with_their_location', () async {
    await const PhotoManagerBackupAccessRequester().request();

    expect(calls.map((c) => c.method), ['requestPermissionExtend']);
    final arguments = calls.single.arguments as Map<Object?, Object?>;
    final android = arguments['androidPermission']! as Map<Object?, Object?>;
    expect(android['mediaLocation'], isTrue);
    // Photos and videos, not audio.
    expect(android['type'], RequestType.common.value);
  });

  test('nothing_else_can_be_raised', () async {
    await const PhotoManagerBackupAccessRequester().request();

    expect(
      calls.map((c) => c.method).toSet().intersection({
        'presentLimited',
        'openSetting',
        'ignorePermissionCheck',
      }),
      isEmpty,
    );
  });

  test('building_the_settings_opener_opens_nothing', () {
    const PhotoManagerAppSettingsOpener();

    expect(calls, isEmpty);
  });

  test('the_settings_opener_sends_only_openSetting', () async {
    await const PhotoManagerAppSettingsOpener().open();

    expect(calls.map((c) => c.method), ['openSetting']);
  });
}
