// The phone's side of the stuck notice without a phone: what is pending and what is shown.

import 'package:photos/backup/stuck_notice.dart';

final class FakeStuckNotice implements StuckNoticePlatform {
  /// The delay of the pending notice, or null.
  Duration? pending;

  /// Whether a notice is on the lock screen.
  var shown = false;

  /// Whether notifications are allowed now, and what asking answers.
  var allows = false;
  var grants = true;

  /// How often the phone was asked for the permission, and sent to its settings.
  var asked = 0;
  var settingsOpened = 0;

  /// The pending notice's time has come.
  void fire() {
    pending = null;
    shown = true;
  }

  @override
  Future<bool> allowed() async => allows;

  @override
  Future<bool> ask() async {
    asked++;
    return allows = grants;
  }

  @override
  Future<void> schedule(Duration delay, StuckNoticeWords words) async {
    pending = delay;
  }

  @override
  Future<void> cancel() async {
    pending = null;
    shown = false;
  }

  @override
  Future<void> showSettings() async => settingsOpened++;
}
