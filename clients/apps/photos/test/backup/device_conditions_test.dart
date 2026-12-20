// The device conditions (iOS and Android answer the same channel,
// `dev.stube.photos/device_conditions`): what the platform's answer becomes for the backup policy, and what a missing or broken answer becomes. A figure the
// phone cannot give is never read as "fine to upload": it is offline, constrained, expensive,
// battery-saving and not charging (mobile-apps D7, D8).
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/device_conditions.dart';

Map<Object?, Object?> _payload({
  Object? link = 'wifi',
  Object? expensive = false,
  Object? constrained = false,
  Object? lowPowerMode = false,
  Object? battery = 'unplugged',
}) => {
  'link': link,
  'expensive': expensive,
  'constrained': constrained,
  'lowPowerMode': lowPowerMode,
  'battery': battery,
};

BackupDecision _decide(
  DeviceConditions conditions, {
  BackupPolicy policy = const BackupPolicy(),
  String resource = 'photo',
  RunOrigin origin = RunOrigin.scheduled,
}) => policy.decide(resource, conditions, origin: origin);

final class _Bridge implements DeviceConditionsBridge {
  _Bridge(this.answer);
  Future<Object?> Function() answer;
  var reads = 0;

  @override
  Future<Object?> read() {
    reads++;
    return answer();
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  group('the platform answer', () {
    test('unmetered_wifi_proceeds_on_the_default_policy', () {
      final conditions = conditionsFromPlatform(_payload());

      expect(conditions.network.link, NetworkLink.wifi);
      expect(_decide(conditions), BackupDecision.proceed);
      expect(conditions.batterySaver, isFalse);
      expect(conditions.charging, isFalse);
    });

    test('an_expensive_wifi_is_metered_and_counts_as_cellular', () {
      final conditions = conditionsFromPlatform(_payload(expensive: true));

      expect(conditions.network.metered, isTrue);
      expect(_decide(conditions), BackupDecision.waitingForWifi);
      expect(
        _decide(
          conditions,
          policy: const BackupPolicy(cellular: CellularUse.photos),
        ),
        BackupDecision.proceed,
      );
    });

    test('low_data_mode_is_constrained_and_counts_as_cellular', () {
      final conditions = conditionsFromPlatform(_payload(constrained: true));

      expect(conditions.network.constrained, isTrue);
      expect(_decide(conditions), BackupDecision.waitingForWifi);
    });

    test('a_cellular_link_waits_unless_the_person_allowed_it', () {
      final conditions = conditionsFromPlatform(
        _payload(link: 'cellular', expensive: true),
      );

      expect(conditions.network.link, NetworkLink.cellular);
      expect(_decide(conditions), BackupDecision.waitingForWifi);
      expect(
        _decide(
          conditions,
          policy: const BackupPolicy(cellular: CellularUse.photos),
        ),
        BackupDecision.proceed,
      );
      expect(
        _decide(
          conditions,
          policy: const BackupPolicy(cellular: CellularUse.photos),
          resource: 'video',
        ),
        BackupDecision.waitingForWifi,
      );
    });

    test('no_link_is_offline', () {
      final conditions = conditionsFromPlatform(_payload(link: 'none'));

      expect(conditions.network.link, NetworkLink.none);
      expect(_decide(conditions), BackupDecision.offline);
    });

    test('low_power_mode_pauses_a_scheduled_run_and_not_an_explicit_one', () {
      final conditions = conditionsFromPlatform(_payload(lowPowerMode: true));

      expect(conditions.batterySaver, isTrue);
      expect(_decide(conditions), BackupDecision.batterySaver);
      expect(
        _decide(conditions, origin: RunOrigin.explicit),
        BackupDecision.proceed,
      );
    });

    for (final (state, charging) in [
      ('charging', true),
      ('full', true),
      ('unplugged', false),
      ('unknown', false),
    ]) {
      test(
        'a_battery_that_is_${state}_is_${charging ? 'charging' : 'not_charging'}',
        () {
          final conditions = conditionsFromPlatform(_payload(battery: state));

          expect(conditions.charging, charging);
          expect(
            _decide(
              conditions,
              policy: const BackupPolicy(onlyWhileCharging: true),
            ),
            charging
                ? BackupDecision.proceed
                : BackupDecision.waitingForCharger,
          );
        },
      );
    }

    test('an_answer_without_a_roaming_key_is_not_roaming_as_on_ios', () {
      final conditions = conditionsFromPlatform(
        _payload(link: 'cellular', expensive: true),
      );

      expect(conditions.network.roaming, isFalse);
      expect(conditions.network.isRoaming, isFalse);
      expect(_decide(conditions), BackupDecision.waitingForWifi);
    });

    group('roaming, where the platform says it (Android)', () {
      const allowed = BackupPolicy(cellular: CellularUse.photosAndVideos);

      test('roaming_mobile_data_never_uploads_even_when_allowed', () {
        final conditions = conditionsFromPlatform({
          ..._payload(link: 'cellular', expensive: true),
          'roaming': true,
        });

        expect(conditions.network.isRoaming, isTrue);
        expect(_decide(conditions, policy: allowed), BackupDecision.roaming);
        expect(
          _decide(conditions, policy: allowed, origin: RunOrigin.explicit),
          BackupDecision.roaming,
        );
      });

      test('mobile_data_that_is_not_roaming_follows_the_policy', () {
        final conditions = conditionsFromPlatform({
          ..._payload(link: 'cellular', expensive: true),
          'roaming': false,
        });

        expect(conditions.network.isRoaming, isFalse);
        expect(_decide(conditions, policy: allowed), BackupDecision.proceed);
      });

      test('a_roaming_flag_that_is_not_a_boolean_is_taken_as_roaming', () {
        for (final unknown in [null, 'no', 0, 'false']) {
          final conditions = conditionsFromPlatform({
            ..._payload(link: 'cellular', expensive: true),
            'roaming': unknown,
          });

          expect(
            _decide(conditions, policy: allowed),
            BackupDecision.roaming,
            reason: '$unknown',
          );
        }
      });

      test(
        'an_android_answer_without_the_roaming_key_cannot_authorize_cellular',
        () {
          for (final policy in [
            const BackupPolicy(cellular: CellularUse.photos),
            allowed,
          ]) {
            final conditions = conditionsFromPlatform({
              ..._payload(link: 'cellular', expensive: true),
              'platform': 'android',
            });

            expect(conditions.network.isRoaming, isTrue);
            expect(_decide(conditions, policy: policy), BackupDecision.roaming);
            expect(
              _decide(conditions, policy: policy, origin: RunOrigin.explicit),
              BackupDecision.roaming,
            );
          }
        },
      );

      test(
        'an_android_answer_that_says_it_is_not_roaming_follows_the_policy',
        () {
          final conditions = conditionsFromPlatform({
            ..._payload(link: 'cellular', expensive: true),
            'platform': 'android',
            'roaming': false,
          });

          expect(_decide(conditions, policy: allowed), BackupDecision.proceed);
        },
      );

      test('an_android_wifi_without_the_roaming_key_is_still_wifi', () {
        final conditions = conditionsFromPlatform({
          ..._payload(),
          'platform': 'android',
        });

        expect(_decide(conditions), BackupDecision.proceed);
      });

      test('an_ios_answer_without_the_key_keeps_its_meaning', () {
        for (final platform in [null, 'ios']) {
          final conditions = conditionsFromPlatform({
            ..._payload(link: 'cellular', expensive: true),
            'platform': ?platform,
          });

          expect(conditions.network.isRoaming, isFalse, reason: '$platform');
          expect(_decide(conditions, policy: allowed), BackupDecision.proceed);
        }
      });

      test('wifi_does_not_roam_whatever_the_flag_says', () {
        final conditions = conditionsFromPlatform({
          ..._payload(),
          'roaming': true,
        });

        expect(conditions.network.isRoaming, isFalse);
        expect(_decide(conditions), BackupDecision.proceed);
      });
    });
  });

  group('an answer that is not whole', () {
    final unknown = conditionsFromPlatform(null);

    test('nothing_at_all_is_offline_constrained_saving_and_not_charging', () {
      expect(unknown.network.link, NetworkLink.none);
      expect(unknown.network.metered, isTrue);
      expect(unknown.network.constrained, isTrue);
      expect(unknown.network.roaming, isFalse);
      expect(unknown.batterySaver, isTrue);
      expect(unknown.charging, isFalse);
      expect(_decide(unknown), BackupDecision.batterySaver);
      expect(
        _decide(unknown, origin: RunOrigin.explicit),
        BackupDecision.offline,
      );
    });

    for (final (name, answer) in <(String, Object?)>[
      ('a_list', <Object?>['wifi']),
      ('a_string', 'wifi'),
      ('a_number', 3),
      ('an_empty_map', <Object?, Object?>{}),
    ]) {
      test('${name}_is_the_same_as_nothing', () {
        final got = conditionsFromPlatform(answer);

        expect(got.network.link, NetworkLink.none);
        expect(got.batterySaver, isTrue);
        expect(got.charging, isFalse);
      });
    }

    for (final link in [null, 'ethernet-ish', '', 7, true]) {
      test('a_link_of_${link.runtimeType}_${link}_is_no_link', () {
        final got = conditionsFromPlatform(_payload(link: link));

        expect(got.network.link, NetworkLink.none);
      });
    }

    test('a_missing_or_mistyped_flag_is_taken_as_the_cautious_value', () {
      final got = conditionsFromPlatform({
        'link': 'wifi',
        'expensive': 'no',
        'lowPowerMode': 0,
        'battery': 4,
      });

      expect(got.network.metered, isTrue, reason: 'expensive unknown');
      expect(got.network.constrained, isTrue, reason: 'constrained missing');
      expect(got.batterySaver, isTrue, reason: 'low power mode unknown');
      expect(got.charging, isFalse, reason: 'battery state unknown');
      expect(_decide(got), BackupDecision.batterySaver);
    });

    test(
      'a_wifi_with_unknown_flags_does_not_upload_under_the_default_policy',
      () {
        final got = conditionsFromPlatform({
          'link': 'wifi',
          'lowPowerMode': false,
        });

        expect(_decide(got), BackupDecision.waitingForWifi);
      },
    );

    test('a_whole_answer_is_taken_as_it_is', () {
      final got = conditionsFromPlatform({
        'link': 'wifi',
        'expensive': false,
        'constrained': false,
        'lowPowerMode': false,
        'battery': 'charging',
        'extra': 'ignored',
      });

      expect(_decide(got), BackupDecision.proceed);
      expect(got.charging, isTrue);
    });
  });

  group('asking the platform', () {
    test('each_call_asks_again', () async {
      final bridge = _Bridge(() async => _payload());
      final read = deviceConditionsFrom(bridge: bridge);

      await read();
      await read();

      expect(bridge.reads, 2);
    });

    test('a_change_between_two_calls_is_seen', () async {
      var link = 'wifi';
      final read = deviceConditionsFrom(
        bridge: _Bridge(() async => _payload(link: link)),
      );

      expect((await read()).network.link, NetworkLink.wifi);
      link = 'none';
      expect((await read()).network.link, NetworkLink.none);
    });

    final failures = <String, Future<Object?> Function()>{
      'a_platform_error': () async =>
          throw PlatformException(code: 'unavailable'),
      'a_missing_plugin': () async => throw MissingPluginException(),
      'any_other_exception': () async => throw const FormatException('x'),
      'a_null_answer': () async => null,
      'a_thrown_error': () async => throw StateError('broken'),
      'a_type_error': () async => throw TypeError(),
      'an_assertion_error': () async => throw AssertionError('x'),
    };
    failures.forEach((name, answer) {
      test('${name}_reads_as_unknown_not_as_fine', () async {
        final read = deviceConditionsFrom(bridge: _Bridge(answer));

        final got = await read();

        expect(got.network.link, NetworkLink.none);
        expect(got.batterySaver, isTrue);
        expect(got.charging, isFalse);
      });
    });

    test('an_answer_that_never_comes_reads_as_unknown', () async {
      final read = deviceConditionsFrom(
        bridge: _Bridge(() => Completer<Object?>().future),
        timeout: const Duration(milliseconds: 20),
      );

      final got = await read();

      expect(got.network.link, NetworkLink.none);
      expect(got.batterySaver, isTrue);
    });

    test('a_failure_does_not_poison_the_next_call', () async {
      var fail = true;
      final read = deviceConditionsFrom(
        bridge: _Bridge(() async {
          if (fail) throw PlatformException(code: 'unavailable');
          return _payload();
        }),
      );

      expect((await read()).network.link, NetworkLink.none);
      fail = false;
      expect((await read()).network.link, NetworkLink.wifi);
    });
  });

  group('the app channel', () {
    const channel = MethodChannel('dev.stube.photos/device_conditions');
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    final calls = <MethodCall>[];

    setUp(calls.clear);
    tearDown(() => messenger.setMockMethodCallHandler(channel, null));

    test('asks_read_without_arguments_and_maps_the_answer', () async {
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call);
        return _payload(link: 'cellular', expensive: true, battery: 'charging');
      });

      final got = await deviceConditionsFrom()();

      expect(calls.single.method, 'read');
      expect(calls.single.arguments, isNull);
      expect(got.network.link, NetworkLink.cellular);
      expect(got.charging, isTrue);
    });

    test('a_platform_that_refuses_reads_as_unknown', () async {
      messenger.setMockMethodCallHandler(
        channel,
        (_) async => throw PlatformException(code: 'unavailable'),
      );

      final got = await deviceConditionsFrom()();

      expect(got.network.link, NetworkLink.none);
      expect(got.batterySaver, isTrue);
    });

    test('a_platform_without_the_channel_reads_as_unknown', () async {
      final got = await deviceConditionsFrom()();

      expect(got.network.link, NetworkLink.none);
      expect(got.batterySaver, isTrue);
      expect(got.charging, isFalse);
    });
  });
}
