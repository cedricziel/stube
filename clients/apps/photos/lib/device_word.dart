import 'package:flutter/foundation.dart';
import 'package:stube_photos/stube_photos.dart' show deviceWord;

export 'package:stube_photos/stube_photos.dart' show debugTablet, deviceWord;

/// The label of the field that names the backup folder: "iPhone name", "Tablet name".
String deviceNameLabel([TargetPlatform? platform]) {
  final word = deviceWord(platform);
  return '${word.startsWith('i') ? word : '${word[0].toUpperCase()}${word.substring(1)}'} name';
}

/// The switch that pauses backup to save power, named after the system's own setting.
String batterySaverSetting([TargetPlatform? platform]) =>
    (platform ?? defaultTargetPlatform) == TargetPlatform.iOS
    ? 'Pause in Low Power Mode'
    : 'Pause when Battery Saver is on';
