import 'dart:async';

import 'package:flutter/services.dart';

import 'backup_policy.dart';

/// What the phone is doing right now, as the platform tells it: the one question the app's
/// channel `dev.stube.photos/device_conditions` answers on iOS (`DeviceConditions.swift`) and on
/// Android (`DeviceConditionsPlugin.kt`).
abstract interface class DeviceConditionsBridge {
  /// The platform's answer, as the channel gives it: a map of
  /// `link` (`wifi`, `cellular` or `none`), `expensive`, `constrained` (booleans: the path is
  /// expensive, as a mobile link or a personal hotspot is, and Low Data Mode is on),
  /// `lowPowerMode` (boolean: Low Power Mode, Battery Saver) and `battery` (`charging`, `full`,
  /// `unplugged` or `unknown`), and, on Android, `platform` (`android`) and `roaming` (boolean:
  /// the mobile link roams).
  Future<Object?> read();
}

/// [DeviceConditionsBridge] over the app's channel. A platform without the channel throws
/// [MissingPluginException], which [deviceConditionsFrom] reads as "unknown".
final class MethodChannelDeviceConditionsBridge
    implements DeviceConditionsBridge {
  /// The bridge on the app's channel.
  const MethodChannelDeviceConditionsBridge();

  static const _channel = MethodChannel('dev.stube.photos/device_conditions');

  @override
  Future<Object?> read() => _channel.invokeMethod<Object?>('read');
}

/// The conditions of a phone that cannot say how it is doing: no network, so nothing uploads;
/// an expensive and constrained one for anything that looks only at the flags; battery saver
/// on, so a scheduled run waits; not charging, so a run that wants the charger waits. A figure
/// the phone cannot give is never read as permission (mobile-apps D7).
const unknownDeviceConditions = DeviceConditions(
  network: NetworkState(
    link: NetworkLink.none,
    metered: true,
    constrained: true,
  ),
  batterySaver: true,
);

/// The policy's view of a platform answer (see [DeviceConditionsBridge.read]).
///
/// Anything the answer does not say outright is taken the cautious way: no `link` of a known
/// kind is no network, an `expensive`, `constrained` or `lowPowerMode` that is not a boolean
/// is `true`, and a `battery` that is not `charging` or `full` is not charging. An answer
/// that is not a map is [unknownDeviceConditions].
///
/// Roaming is only what the platform says. An answer without a `roaming` key comes from a
/// platform with no signal for it (iOS): none is claimed and the policy's roaming guard does not
/// apply there. An Android answer (`platform` is `android`) always has the signal, so one
/// without the key is a broken answer and counts as roaming: it can never authorize mobile
/// data. Where the key is present a boolean is taken as it is, and anything else (the platform
/// could not tell) as roaming. Only a mobile link roams, whatever the key says.
DeviceConditions conditionsFromPlatform(Object? answer) {
  if (answer is! Map) return unknownDeviceConditions;
  final link = switch (answer['link']) {
    'wifi' => NetworkLink.wifi,
    'cellular' => NetworkLink.cellular,
    _ => NetworkLink.none,
  };
  return DeviceConditions(
    network: NetworkState(
      link: link,
      metered: answer['expensive'] != false,
      constrained: answer['constrained'] != false,
      roaming:
          (answer['platform'] == 'android' || answer.containsKey('roaming')) &&
          answer['roaming'] != false,
    ),
    batterySaver: answer['lowPowerMode'] != false,
    charging: switch (answer['battery']) {
      'charging' || 'full' => true,
      _ => false,
    },
  );
}

/// The conditions callback of a run (`ForegroundBackup.conditions`): it asks the platform every
/// time, so a phone that leaves Wi-Fi, enters Low Data Mode or starts saving battery is seen at
/// the next question.
///
/// A platform that throws (an [Exception] or an [Error]), has no channel, answers nothing or
/// takes longer than [timeout] reads as [unknownDeviceConditions]; it never throws and never
/// reads as "fine".
Future<DeviceConditions> Function() deviceConditionsFrom({
  DeviceConditionsBridge bridge = const MethodChannelDeviceConditionsBridge(),
  Duration timeout = const Duration(seconds: 5),
}) => () async {
  try {
    return conditionsFromPlatform(await bridge.read().timeout(timeout));
  } on Object {
    return unknownDeviceConditions;
  }
};
