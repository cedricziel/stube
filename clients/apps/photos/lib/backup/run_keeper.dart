import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:stube_ui/stube_ui.dart' show StubeLanguage;

/// Keeps the app working for a run after the person leaves it.
abstract interface class RunKeeper {
  /// Asks the phone to; false when it will not, so leaving the app ends the run. On an iPhone the
  /// answer comes once the system has started the task, not when it accepted the request.
  Future<bool> hold();

  /// Says in the phone's notification how far the run is: [done] of [total] items, and [bytes] of
  /// [bytesTotal] inside them, which moves while one large item goes. With [words] the notification
  /// says those instead of the count, and its bar stands at [bar] of a million, or has no measure
  /// while that is null.
  Future<void> show({
    required int done,
    required int? total,
    int bytes = 0,
    int? bytesTotal,
    String? words,
    int? bar,
  });

  /// Lets go: the run is over.
  Future<void> release();

  /// Called when the phone takes the hold back while the run goes, in front of the person or not.
  set onLost(VoidCallback? callback);
}

/// The channel of [tellNoticeLanguage]. It asks nothing of the phone.
const noticeLanguageChannel = MethodChannel('dev.stube.photos/notice_language');

/// Tells the phone the language [chosen] for the account, or null for the phone's own, for the
/// words the phone puts on its notifications itself. Android keeps it for the runs without the app.
Future<void> tellNoticeLanguage(StubeLanguage? chosen) async {
  if (defaultTargetPlatform != TargetPlatform.android &&
      defaultTargetPlatform != TargetPlatform.iOS) {
    return;
  }
  try {
    await noticeLanguageChannel.invokeMethod<void>('choose', chosen?.tag);
  } on Object {
    // No activity around the app: the last known language stays.
  }
}

/// The foreground service behind `MainActivity` on Android, and on an iPhone the system's
/// continued processing task (iOS 26 and later). Elsewhere, and on a phone that refuses, nothing
/// holds the run; nothing is thrown.
final class MethodChannelRunKeeper implements RunKeeper {
  /// The hold of a backup run.
  MethodChannelRunKeeper() : _owner = 'backup';

  /// The hold of a share that is being added, on Android only. The service and its notification
  /// are one: it stays up while either owner holds it.
  MethodChannelRunKeeper.share() : _owner = 'share';

  static const _channel = MethodChannel('dev.stube.photos/run');

  // One channel has one handler, so every keeper that wants to hear of a loss is told from here.
  static final _listening = <MethodChannelRunKeeper>{};

  VoidCallback? _lost;

  final String _owner;

  bool get _supported => switch (defaultTargetPlatform) {
    TargetPlatform.android => true,
    TargetPlatform.iOS => _owner == 'backup',
    _ => false,
  };

  @override
  Future<bool> hold() async => await _call<bool>('hold') ?? false;

  @override
  Future<void> show({
    required int done,
    required int? total,
    int bytes = 0,
    int? bytesTotal,
    String? words,
    int? bar,
  }) => _call<void>('show', {
    'done': done,
    'total': total,
    'bytes': bytes,
    'bytesTotal': bytesTotal,
    'words': words,
    'bar': bar,
  });

  @override
  Future<void> release() => _call<void>('release');

  @override
  set onLost(VoidCallback? callback) {
    _lost = callback;
    callback == null ? _listening.remove(this) : _listening.add(this);
  }

  Future<T?> _call<T>(
    String method, [
    Map<String, Object?> arguments = const {},
  ]) async {
    if (!_supported) return null;
    try {
      // Listened from the first call on: there is an app, and so a channel, only then.
      _channel.setMethodCallHandler((call) async {
        if (call.method != 'lost') return;
        for (final keeper in _listening.toList()) {
          keeper._lost?.call();
        }
      });
      return await _channel.invokeMethod<T>(method, {
        ...arguments,
        'owner': _owner,
      });
    } on Object {
      // No activity, no app around the run, or a phone that refuses: nothing holds it.
      return null;
    }
  }
}
