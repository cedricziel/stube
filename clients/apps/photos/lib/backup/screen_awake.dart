import 'package:flutter/services.dart';

/// Keeps the phone's screen on while the app asks for it, so a run the person watches is not
/// ended by the screen turning off.
abstract interface class ScreenAwake {
  /// Keeps the screen on, or with [on] false lets it turn off again.
  Future<void> keepOn({required bool on});
}

/// The window flag `MainActivity` sets on Android. A phone that refuses is not a reason to
/// stop a backup, so nothing is thrown.
final class MethodChannelScreenAwake implements ScreenAwake {
  /// The app's channel.
  const MethodChannelScreenAwake();

  static const _channel = MethodChannel('dev.stube.photos/screen');

  @override
  Future<void> keepOn({required bool on}) async {
    try {
      await _channel.invokeMethod<void>('keepOn', on);
    } on PlatformException {
      // The screen turns off as usual.
    } on MissingPluginException {
      // No activity to ask.
    }
  }
}
