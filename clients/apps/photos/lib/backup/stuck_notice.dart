import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';

import 'account_scope.dart';
import 'automatic_backup.dart';
import 'backup_enrollment.dart';
import 'backup_registration.dart';
import 'backup_status_reader.dart';
import 'covered_library.dart';
import 'library_scan.dart';
import 'library_source.dart';
import 'overdue_backup.dart';
import 'run_progress.dart';

/// How long items wait with nothing saved before the phone says so (mobile-apps A42).
const stuckNoticeAfter = overdueBackupAfter;

/// Whether, as far as a run that goes knows, something is still to be saved: before the library
/// is listed it may be.
bool stillWaits(RunProgress progress) =>
    progress.itemsLeft != 0 || progress.itemsWaiting > 0;

/// What the notice says, in the language of the account. It names no file, account or count: it
/// is read on a locked phone.
final class StuckNoticeWords {
  /// The words of one notice.
  const StuckNoticeWords({
    required this.channel,
    required this.title,
    required this.body,
  });

  /// The name of the notification channel in Android's settings.
  final String channel;

  /// The first line.
  final String title;

  /// The second line.
  final String body;
}

/// What the notice needs of the phone.
abstract interface class StuckNoticePlatform {
  /// Whether the phone shows this app's notifications.
  Future<bool> allowed();

  /// Asks the person for that, and says the answer.
  Future<bool> ask();

  /// Shows the notice after [delay], also when the app is not running, in place of a pending one.
  Future<void> schedule(Duration delay, StuckNoticeWords words);

  /// Takes back a pending or shown notice.
  Future<void> cancel();

  /// Opens the phone's notification settings of this app.
  Future<void> showSettings();

  /// Whether the person tapped the notice since this was last asked.
  Future<bool> takeTap();

  /// Calls [tapped] when the notice is tapped while the app runs; null stops.
  void listen(void Function()? tapped);
}

/// `dev.stube.photos/stuck_notice` (`StuckNotice.kt`, `StuckNotice.swift`). Where it is missing
/// nothing is allowed and nothing is scheduled.
final class MethodChannelStuckNotice implements StuckNoticePlatform {
  /// The phone's side.
  const MethodChannelStuckNotice();

  /// The channel's name.
  static const channelName = 'dev.stube.photos/stuck_notice';

  static const _channel = MethodChannel(channelName);

  Future<bool> _asked(String method) async {
    try {
      return await _channel.invokeMethod<bool>(method) ?? false;
    } on MissingPluginException {
      return false;
    } on PlatformException {
      return false;
    }
  }

  @override
  Future<bool> allowed() => _asked('allowed');

  @override
  Future<bool> ask() => _asked('ask');

  @override
  Future<void> schedule(Duration delay, StuckNoticeWords words) =>
      _channel.invokeMethod<void>('schedule', {
        'delaySeconds': delay.inSeconds,
        'channel': words.channel,
        'title': words.title,
        'body': words.body,
      });

  @override
  Future<void> cancel() => _asked('cancel');

  @override
  Future<void> showSettings() => _asked('showSettings');

  @override
  Future<bool> takeTap() => _asked('takeTap');

  @override
  void listen(void Function()? tapped) => _channel.setMethodCallHandler(
    tapped == null
        ? null
        : (call) async {
            if (call.method == 'tapped') tapped();
          },
  );
}

/// What the phone knows now about whether backup gets anywhere.
final class StuckReading {
  /// A reading.
  const StuckReading({
    required this.saved,
    required this.waiting,
    this.phoneWait = false,
  });

  /// Automatic backup is off, or this phone backs nothing up.
  static const nothing = StuckReading(saved: 0, waiting: false);

  /// How many items are backed up.
  final int saved;

  /// Whether a photo or video waits to be sent.
  final bool waiting;

  /// Whether the last try stopped only for the phone itself ([waitsForPhoneReasons]).
  final bool phoneWait;
}

/// Reads the account's [StuckReading] from its files in [durable] and, where the ledger holds
/// nothing unsent, from the phone's library in [source]. It asks the server nothing and writes
/// nothing. Null when it cannot be told.
Future<StuckReading?> readStuck({
  required Directory durable,
  required AccountScope scope,
  required OpenBackupLedger openLedger,
  LibrarySource? source,
  bool Function()? cancelled,
}) async {
  try {
    final since = await AutomaticBackupSwitch(durable, scope).onSince();
    if (since == null) return StuckReading.nothing;
    final setup = await readBackupSetup(durable, scope);
    if (setup == null || setup.off) return StuckReading.nothing;
    final enrollment = await resolveBackupEnrollment(
      durable: durable,
      scope: scope,
      openLedger: openLedger,
    );
    if (enrollment is BackupNotEnrolled) return StuckReading.nothing;
    if (enrollment is! BackupEnrolled) return null;
    final BackupEnrolled(:ledger, :deviceId) = enrollment;
    try {
      final includeVideos = setup.policy.includeVideos;
      final status = await ledger.readStatus(
        deviceId,
        listLimit: 0,
        includeVideos: includeVideos,
      );
      var waiting = status.queued > 0;
      if (!waiting && source != null) {
        final access = await source.access();
        if (access != LibraryAccess.full && access != LibraryAccess.limited) {
          return null;
        }
        final unseen = await countNotRecorded(
          coveredLibrary(
            source,
            since: setup.since,
            albums: setup.albums,
            sharedAlbums: setup.coveredShared,
          ),
          ledger,
          deviceId,
          includeVideos: includeVideos,
          cancelled: cancelled,
        );
        if (unseen == null) return null;
        waiting = unseen > 0;
      }
      final (success: _, :stopReason) = await ledger.lastOutcome(since: since);
      return StuckReading(
        saved: status.done,
        waiting: waiting,
        phoneWait: waitsForPhoneReasons.contains(stopReason),
      );
    } finally {
      await ledger.close();
    }
  } on Object {
    return null;
  }
}

/// The account's notice. Its file in [durable], `stuck-notice.json`, is the switch: without it the
/// notice is off. It remembers how much was saved and since when something has waited, so that a
/// stuck period is told once.
final class StuckNotice {
  /// The notice of [scope].
  StuckNotice(this.durable, this.scope, this.phone);

  /// The account's durable folder.
  final Directory durable;

  /// The account and server the switch belongs to.
  final AccountScope scope;

  /// The phone.
  final StuckNoticePlatform phone;

  File get _file => File('${durable.path}/stuck-notice.json');

  Future<({int? saved, DateTime? since})?> _read() async {
    try {
      final json = jsonDecode(await _file.readAsString());
      if (json is! Map ||
          json['server'] != scope.server ||
          json['account'] != scope.account) {
        return null;
      }
      final saved = json['saved'], since = json['since'];
      return (
        saved: saved is int ? saved : null,
        since: since is int ? DateTime.fromMillisecondsSinceEpoch(since) : null,
      );
    } on Object {
      return null;
    }
  }

  Future<void> _write({int? saved, DateTime? since}) async {
    final temp = File('${_file.path}.tmp');
    await temp.writeAsString(
      jsonEncode({
        'server': scope.server,
        'account': scope.account,
        'saved': ?saved,
        'since': ?since?.millisecondsSinceEpoch,
      }),
      flush: true,
    );
    await temp.rename(_file.path);
  }

  /// Whether the person turned the notice on.
  Future<bool> isOn() async => await _read() != null;

  /// Asks for the permission and turns the notice on; false, and nothing changes, when refused.
  Future<bool> turnOn() async {
    if (!await phone.ask()) return false;
    await durable.create(recursive: true);
    await _write();
    return true;
  }

  /// Turns it off and takes it back.
  Future<void> turnOff() async {
    await phone.cancel();
    try {
      await _file.delete();
    } on PathNotFoundException {
      // Already off.
    }
  }

  static bool _told(DateTime? since, DateTime now) =>
      since != null && !now.isBefore(since.add(stuckNoticeAfter));

  /// Schedules, keeps or takes back the notice for what was read.
  Future<void> look(
    StuckReading? reading,
    StuckNoticeWords words, {
    required DateTime now,
  }) async {
    final state = await _read();
    if (state == null || reading == null) return;
    final saved = reading.saved;
    var since = state.since;
    if (!reading.waiting || saved > (state.saved ?? saved)) {
      await phone.cancel();
      since = null;
    }
    if (reading.waiting && !_told(since, now)) {
      // While notifications are off Android takes a plan and shows nothing, so none is made
      // that would count as told.
      if (reading.phoneWait || !await phone.allowed()) {
        await phone.cancel();
        since = null;
      } else {
        since ??= now;
        // The person may have turned it off meanwhile.
        if (!await isOn()) return;
        await phone.schedule(
          since.add(stuckNoticeAfter).difference(now),
          words,
        );
      }
    }
    if (await isOn()) await _write(saved: saved, since: since);
  }

  /// A run just saved something: the day starts again while [waiting] says something else
  /// does, and otherwise there is nothing to tell. Also should the run never end.
  Future<void> saved(
    StuckNoticeWords words, {
    required DateTime now,
    required bool waiting,
  }) async {
    final state = await _read();
    if (state == null) return;
    await phone.cancel();
    // Nothing is planned until the phone has taken the new plan.
    await _write(saved: state.saved);
    if (!waiting || !await phone.allowed()) return;
    await phone.schedule(stuckNoticeAfter, words);
    if (await isOn()) await _write(saved: state.saved, since: now);
  }

  /// Takes it back while another account is shown; the switch stays.
  Future<void> pause({required DateTime now}) async {
    final state = await _read();
    await phone.cancel();
    if (state == null || _told(state.since, now)) return;
    await _write(saved: state.saved);
  }
}
