// The phone's side of the stuck notice without a phone: what is pending and what is shown.

import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/stuck_notice.dart';

final class FakeStuckNotice implements StuckNoticePlatform {
  /// Scheduling fails, as iOS does when it does not authorize the app.
  var fails = false;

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

  /// A tap on the notice that nobody has asked about yet.
  var tapped = false;
  void Function()? _listener;

  /// The person taps the notice.
  void tap() {
    tapped = true;
    _listener?.call();
  }

  @override
  Future<bool> takeTap() async {
    final was = tapped;
    tapped = false;
    return was;
  }

  @override
  void listen(void Function()? tapped) => _listener = tapped;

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
    if (fails) throw PlatformException(code: 'schedule_failed');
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

/// Writes a finished backup setup of [scope] into [durable], sending videos too.
void writeStuckSetup(Directory durable, AccountScope scope) =>
    File('${durable.path}/$backupSetupFileName').writeAsStringSync(
      jsonEncode({
        'version': 1,
        'server': scope.server,
        'account': scope.account,
        'state': 'complete',
        'deviceId': '01a26f42-61de-7532-a567-24ef9be60008',
        'deviceName': 'Phone',
        'household': 'h1',
        'since': null,
        'confirmedAt': 0,
        'policy': {
          'cellular': 'never',
          'pauseOnBatterySaver': true,
          'onlyWhileCharging': false,
          'includeVideos': true,
        },
      }),
    );
