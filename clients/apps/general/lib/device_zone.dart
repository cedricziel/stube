import 'package:flutter/services.dart';

/// Hub's native side, which knows the time zone. Dart only knows its abbreviation, and may keep
/// the one Hub started in.
const deviceZoneChannel = OptionalMethodChannel('dev.stube.general/zone');

/// The IANA name of a zone, such as `Europe/Berlin`, and how far it is from UTC now.
typedef DeviceZone = ({String name, Duration offset});

/// The zone this device is in now, or null when it does not say. People travel, so ask again
/// each time it matters.
Future<DeviceZone?> deviceZone() async {
  try {
    return switch (await deviceZoneChannel.invokeMapMethod<String, Object?>(
      'now',
    )) {
      {'name': final String name, 'offset': final int seconds}
          when name.isNotEmpty =>
        (name: name, offset: Duration(seconds: seconds)),
      _ => null,
    };
  } on PlatformException {
    return null;
  }
}

/// What the clock of a device in [zone] shows at [now], or [now] where the device does not say.
DateTime deviceTime(DateTime now, DeviceZone? zone) =>
    zone == null ? now : now.toUtc().add(zone.offset);
