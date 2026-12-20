import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/share_intake.dart';
import 'package:photos/import/staging_area.dart';

// The wire between Dart and the Android plugin (photos-share-import 4.2b): the
// calls carry no URI, and what the platform answers is mapped, never trusted
// beyond its fixed words.
void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel(shareIntakeChannelName);
  late List<MethodCall> calls;
  late Future<Object?> Function(MethodCall) answer;
  late MethodChannelShareIntake bridge;

  setUp(() {
    calls = [];
    answer = (call) async => null;
    binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, (call) {
      calls.add(call);
      return answer(call);
    });
    bridge = MethodChannelShareIntake(channel: channel);
  });
  tearDown(() {
    binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, null);
  });

  Future<NativeCopy> copy() => bridge.copyItem(
    shareId: 4,
    index: 2,
    directory: '/stage/b1',
    name: 's2',
    capRoom: 100,
    spaceRoom: 90,
    declaredSize: 10,
  );

  test('the_channel_has_the_documented_name', () {
    expect(shareIntakeChannelName, 'dev.stube.photos/share_intake');
  });

  test('copy_item_sends_ids_and_room_and_never_a_uri', () async {
    answer = (call) async => {'outcome': 'copied', 'size': 10};

    final out = await copy();

    expect(out, isA<NativeCopied>().having((c) => c.size, 'size', 10));
    expect(calls.single.method, 'copyItem');
    expect(Map<String, Object?>.from(calls.single.arguments as Map), {
      'shareId': 4,
      'index': 2,
      'directory': '/stage/b1',
      'name': 's2',
      'capRoom': 100,
      'spaceRoom': 90,
      'declaredSize': 10,
    });
  });

  test('no_other_call_carries_a_uri_either', () async {
    answer = (call) async => switch (call.method) {
      'markEligible' => 2,
      'describe' => <Object?>[],
      _ => null,
    };

    await bridge.activeShare();
    await bridge.markEligible(4);
    await bridge.describe(4);
    await bridge.cancel(4);
    await bridge.finish(4);

    expect(calls.map((c) => c.method), [
      'activeShare',
      'markEligible',
      'describe',
      'cancel',
      'finish',
    ]);
    for (final call in calls) {
      final args = call.arguments;
      expect(
        args == null || args is Map && args.keys.every((k) => k == 'shareId'),
        isTrue,
      );
    }
  });

  test('each_fixed_outcome_maps_to_one_answer', () async {
    Future<NativeCopy> as(Map<String, Object?> reply) {
      answer = (call) async => reply;
      return copy();
    }

    expect(
      await as({'outcome': 'unreadable', 'cause': 'denied'}),
      isA<NativeUnreadable>(),
    );
    expect(
      await as({'outcome': 'budget', 'which': 'no_space'}),
      isA<NativeBudgetStop>().having((b) => b.which, 'which', 'no_space'),
    );
    expect(await as({'outcome': 'cancelled'}), isA<NativeCancelled>());
    expect(
      await as({'outcome': 'refused', 'reason': 'name_taken'}),
      isA<NativeRefused>(),
    );
  });

  test('an_unknown_outcome_is_a_failure_not_a_guess', () async {
    answer = (call) async => {'outcome': 'fine'};
    await expectLater(copy(), throwsA(isA<PlatformCopyFailed>()));
    answer = (call) async => null;
    await expectLater(copy(), throwsA(isA<PlatformCopyFailed>()));
  });

  test('a_platform_error_is_the_fixed_code_only', () async {
    answer = (call) async => throw PlatformException(
      code: 'cleanup_failed',
      message: '/secret/path',
    );

    await expectLater(
      copy(),
      throwsA(
        isA<PlatformCopyFailed>()
            .having((e) => e.code, 'code', 'cleanup_failed')
            .having((e) => e.toString(), 'text', isNot(contains('secret'))),
      ),
    );
  });

  test(
    'the_active_share_and_the_described_items_are_read_from_plain_maps',
    () async {
      answer = (call) async => switch (call.method) {
        'activeShare' => {
          'shareId': 7,
          'itemCount': 3,
          'leftOut': 1,
          'refused': [
            {'index': 3, 'reason': 'not_media'},
          ],
        },
        'describe' => [
          {
            'index': 0,
            'displayName': 'a.jpg',
            'mediaType': 'image/jpeg',
            'size': 5,
          },
        ],
        _ => null,
      };

      final share = (await bridge.activeShare())!;
      final items = await bridge.describe(7);

      expect(share.shareId, 7);
      expect(share.itemCount, 3);
      expect(share.leftOut, 1);
      expect(share.refused.single, (index: 3, reason: 'not_media'));
      expect(items.single.displayName, 'a.jpg');
      expect(items.single.size, 5);
    },
  );

  test('no_active_share_is_null', () async {
    expect(await bridge.activeShare(), isNull);
  });

  test('pings_from_the_platform_become_events', () async {
    final events = <ShareEvent>[];
    final sub = bridge.events.listen(events.add);
    addTearDown(sub.cancel);

    Future<void> ping(String method, Map<String, Object?> args) =>
        binding.defaultBinaryMessenger.handlePlatformMessage(
          channel.name,
          channel.codec.encodeMethodCall(MethodCall(method, args)),
          (_) {},
        );
    await ping('shareArrived', {'shareId': 9, 'itemCount': 2});
    await ping('shareRefused', {'reason': 'too_many_shares'});
    await ping('progress', {'shareId': 9, 'index': 1, 'bytes': 512});
    await Future<void>.delayed(Duration.zero);

    expect(
      events[0],
      isA<ShareArrived>().having((e) => e.share.shareId, 'id', 9),
    );
    expect(
      events[1],
      isA<ShareNotHeld>().having((e) => e.reason, 'reason', 'too_many_shares'),
    );
    expect(events[2], isA<CopyProgress>().having((e) => e.bytes, 'bytes', 512));
  });
}
