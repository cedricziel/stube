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

bool _isTablet() {
  final views = WidgetsBinding.instance.platformDispatcher.views;
  final display = views.firstOrNull?.display;
  return display != null &&
      display.size.shortestSide / display.devicePixelRatio >= 600;
}
