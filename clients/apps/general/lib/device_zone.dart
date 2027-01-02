import 'package:flutter/services.dart';

/// Hub's native side, which knows the name of the time zone. Dart only knows its abbreviation.
const deviceZoneChannel = OptionalMethodChannel('dev.stube.general/zone');

/// The IANA name of the zone this device is in now, such as `Europe/Berlin`, or null when it
/// does not say. People travel, so ask again each time it matters.
Future<String?> deviceZone() async {
  try {
    final name = await deviceZoneChannel.invokeMethod<String>('name');
    return name == null || name.isEmpty ? null : name;
  } on PlatformException {
    return null;
  }
}
