import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart' show WidgetsBinding;

/// Says whether the device is a tablet in a test; null measures the screen.
@visibleForTesting
bool? debugTablet;

/// What the person calls the device in their hand: "iPhone", "iPad", "phone" or "tablet".
///
/// The screen decides, not the window, so a narrow split view on an iPad still says "iPad".
/// Where there is no view to ask (a run in the background) it is a phone.
String deviceWord([TargetPlatform? platform]) {
  final tablet = debugTablet ?? _isTablet();
  return (platform ?? defaultTargetPlatform) == TargetPlatform.iOS
      ? (tablet ? 'iPad' : 'iPhone')
      : (tablet ? 'tablet' : 'phone');
}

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

bool _isTablet() {
  final views = WidgetsBinding.instance.platformDispatcher.views;
  final display = views.firstOrNull?.display;
  return display != null &&
      display.size.shortestSide / display.devicePixelRatio >= 600;
}
