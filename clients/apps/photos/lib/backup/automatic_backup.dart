import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:stube_core/stube_core.dart';

import 'account_scope.dart';
import 'background_tasks.dart';
import 'backup_enrollment.dart' show backupScopeFor;
import 'backup_policy.dart';
import 'backup_registration.dart' show savedBackupPolicy;
import 'native_reconcile.dart';
import 'native_uploads.dart';

/// The file in the account's durable folder that holds the "Keep backing up automatically" choice.
const automaticBackupFileName = 'automatic-backup.json';

/// The person's choice to keep backing up automatically (amendment A34), kept in the account's own
/// durable folder: `{"version":1,"server":"<origin>","account":"<id>","automatic":true}`; the choice counts
/// only for the server and account named in it. Without the file, or when it cannot be read,
/// the choice is off: nothing runs in the background that the person did not turn on.
final class AutomaticBackupSwitch {
  /// The switch of [scope] in [durable].
  AutomaticBackupSwitch(this.durable, this.scope);

  /// The account's durable folder.
  final Directory durable;

  /// The account and server the choice belongs to.
  final AccountScope scope;

  File get _file => File('${durable.path}/$automaticBackupFileName');

  /// The choice as saved, or null when none was made (no file, or one that cannot be read or is
  /// another account's).
  Future<bool?> saved() async {
    try {
      final json = jsonDecode(await _file.readAsString());
      if (json is Map &&
          json['version'] == 1 &&
          json['server'] == scope.server &&
          json['account'] == scope.account &&
          json['automatic'] is bool) {
        return json['automatic'] as bool;
      }
      return null;
    } on Object {
      return null;
    }
  }

  /// Whether automatic backup is on.
  Future<bool> isOn() async {
    try {
      final json = jsonDecode(await _file.readAsString());
      return json is Map &&
          json['version'] == 1 &&
          json['server'] == scope.server &&
          json['account'] == scope.account &&
          json['automatic'] == true;
    } on Object {
      return false;
    }
  }

  /// When automatic backup was turned on, or null while it is off.
  Future<DateTime?> onSince() async {
    try {
      // Only a choice of the person writes the file.
      return await isOn() ? await _file.lastModified() : null;
    } on FileSystemException {
      return null;
    }
  }

  /// Saves the choice, atomically.
  Future<void> write({required bool on}) async {
    await durable.create(recursive: true);
    final temp = File('${_file.path}.tmp');
    await temp.writeAsString(
      jsonEncode({
        'version': 1,
        'server': scope.server,
        'account': scope.account,
        'automatic': on,
      }),
      flush: true,
    );
    await temp.rename(_file.path);
  }
}

/// Which change to the phone's background requests failed.
enum ScheduleFailure {
  /// No background run was accepted.
  schedule,

  /// No background run was accepted, and the person turned the iPhone's Background App Refresh
  /// off, for the app or altogether.
  refreshDenied,

  /// The same, where Screen Time or a profile does not let the person turn it on.
  refreshRestricted,

  /// Previously requested work could not be cancelled.
  cancel,
}

/// Makes the system's schedule match the person's choice (task 16.1): off cancels the refresh and
/// backup requests; on asks for the next ones, with "only while charging" from the policy saved now.
/// A choice that is on while the setup cannot be read asks for nothing, since a run has nothing to
/// do without it. The system's requests are one-shot, so the headless run calls this at the start of
/// every run to ask for the next one. True when the schedule is as the choice says; the system's
/// channel failing is false, never an error (the next call, at the next start or run, tries again).
///
/// [isCurrent] is asked after the choice and policy were read, just before the system is told: a
/// reconciliation for an account that is no longer the one shown has nothing to say about the
/// schedule, which belongs to the account that is shown now (it returns true, having left it).
Future<bool> keepScheduled({
  required AutomaticBackupSwitch switchFile,
  required Future<BackupPolicy?> Function() policy,
  required BackgroundTasks tasks,
  bool Function()? isCurrent,
}) async {
  return await _updateSchedule(
        switchFile: switchFile,
        policy: policy,
        tasks: tasks,
        isCurrent: isCurrent,
      ) ==
      null;
}

Future<ScheduleFailure?> _updateSchedule({
  required AutomaticBackupSwitch switchFile,
  required Future<BackupPolicy?> Function() policy,
  required BackgroundTasks tasks,
  bool Function()? isCurrent,
}) async {
  var operation = ScheduleFailure.schedule;
  try {
    final saved = await switchFile.isOn() ? await policy() : null;
    if (isCurrent != null && !isCurrent()) return null;
    if (saved == null) {
      operation = ScheduleFailure.cancel;
      await tasks.cancel();
    } else {
      await tasks.schedule(
        requiresExternalPower: saved.onlyWhileCharging,
        wifiOnly: saved.cellular == CellularUse.never,
      );
    }
    return null;
  } on Object {
    if (operation == ScheduleFailure.cancel) return operation;
    return switch (await tasks.refresh()) {
      BackgroundRefresh.denied => ScheduleFailure.refreshDenied,
      BackgroundRefresh.restricted => ScheduleFailure.refreshRestricted,
      BackgroundRefresh.unknown => ScheduleFailure.schedule,
    };
  }
}

/// Keeps the system's schedule as the account's saved choice and policy say (see [keepScheduled]).
Future<bool> keepScheduledFor(
  AccountSession session,
  Directory base,
  BackgroundTasks tasks, {
  bool Function()? isCurrent,
}) {
  final record = session.record;
  final scope = backupScopeFor(record.server, record.accountId);
  final durable = AccountDirectories(base)
      .durableFor(record.server, record.accountId);
  return keepScheduled(
    switchFile: AutomaticBackupSwitch(durable, scope),
    policy: () => savedBackupPolicy(durable, scope),
    tasks: tasks,
    isCurrent: isCurrent,
  );
}

/// At the start of the app, for an account that is signed in and has the choice off (or never made
/// it): stops what the system still holds for it and drops it. A switch that was turned off while
/// the system could not be reached, or while a task would not stop, saved the choice and said the
/// start would apply it; this is that start. Never throws; the next start tries again.
Future<void> reapplyOff(
  AccountSession session,
  Directory base,
  NativeUploads uploads,
) async {
  try {
    final record = session.record;
    final scope = backupScopeFor(record.server, record.accountId);
    final durable = AccountDirectories(base)
        .durableFor(record.server, record.accountId);
    final choice = AutomaticBackupSwitch(durable, scope);
    if (await choice.isOn()) return;
    await NativeReconcile(
      uploads: uploads,
      accountKey: nativeAccountKey(scope),
    ).run(
      automatic: false,
      policy: const BackupPolicy(),
      wanted: (_) async => true,
      // A person may turn it on while the start is still looking: asked again before each stop.
      stillWanted: () async => !await choice.isOn(),
    );
  } on Object {
    // Tried again at the next start.
  }
}

/// What applying a changed setting did to the system's background uploads.
final class SettingApplied {
  /// An outcome.
  const SettingApplied({
    this.stillRunning = 0,
    this.failed = false,
    this.scheduleFailure,
  });

  /// How many of the system's tasks did not stop in time. They are not dropped: the person is told
  /// they are still ending, and the next apply tries again.
  final int stillRunning;

  /// The system's channel failed; the setting is saved, and the next start applies it again.
  final bool failed;

  /// The phone refused to update the schedule, independently of any uploads.
  final ScheduleFailure? scheduleFailure;

  /// Whether the phone finished applying the choice to uploads it already holds.
  bool get uploadsSettled => stillRunning == 0 && !failed;

  /// Whether everything the setting asks for is in effect.
  bool get inEffect => uploadsSettled && scheduleFailure == null;
}

/// Saves a changed backup setting and makes it count at once, not at the next scheduled run (which
/// may be hours away): the person who turns automatic backup off, or goes from mobile data to
/// Wi-Fi only, expects what the system is sending to stop now. The screen that saves a setting calls
/// this and, when [SettingApplied.inEffect] is false, says so.
final class AutomaticBackupControl {
  /// A control for the account [accountKey].
  AutomaticBackupControl({
    required this.switchFile,
    required this.uploads,
    required this.accountKey,
    required this.policy,
    required this.wanted,
    this.tasks,
  });

  /// Where the choice is kept.
  final AutomaticBackupSwitch switchFile;

  /// The system's sessions, or null where there are none (nothing to stop then).
  final NativeUploads? uploads;

  /// The account's key for the system's sessions.
  final String accountKey;

  /// The person's backup policy as saved now.
  final Future<BackupPolicy> Function() policy;

  /// Whether the ledger still uploads the item (see [NativeReconcile.run]).
  final Future<bool> Function(String itemKey) wanted;

  /// The system's schedule, or null where there is none; kept in step with the choice by [apply].
  final BackgroundTasks? tasks;

  final _scheduleFailure = ValueNotifier<ScheduleFailure?>(null);

  /// The operation the phone refused on the last schedule change, if any.
  ValueListenable<ScheduleFailure?> get scheduleFailure => _scheduleFailure;

  final _on = ValueNotifier<bool?>(null);
  var _saves = 0;

  /// The choice as last read or saved here; null until [read] or [setAutomatic] ran.
  ValueListenable<bool?> get on => _on;

  /// Reads the saved choice into [on].
  Future<void> read() async {
    final saves = _saves;
    final saved = await switchFile.isOn();
    // A choice saved meanwhile is newer than what was read.
    if (saves == _saves) _on.value = saved;
  }

  /// Turns automatic backup [on] or off and applies it.
  Future<SettingApplied> setAutomatic({
    required bool on,
    Future<bool> Function(String itemKey)? wanted,
  }) async {
    await switchFile.write(on: on);
    _saves++;
    _on.value = on;
    return apply(wanted: wanted);
  }

  /// Asks the system again for what the saved choice and policy say, and notes in
  /// [scheduleFailure] whether it took it. Unlike [apply] it leaves the uploads alone.
  Future<void> reschedule() async {
    final schedule = tasks;
    if (schedule == null) return;
    _scheduleFailure.value = await _updateSchedule(
      switchFile: switchFile,
      policy: () async {
        try {
          return await policy();
        } on Object {
          return null;
        }
      },
      tasks: schedule,
    );
  }

  /// Applies what is saved now: the switch and the policy. The setting is saved before this lists
  /// the system's chunks, so a chunk handed over by a run that read the setting earlier is either in
  /// that list or is found by the handoff's own look after its submit (`NativeChunkHandoff`).
  ///
  /// [wanted] replaces [this.wanted] for a caller that has the ledger open and knows more.
  Future<SettingApplied> apply({
    Future<bool> Function(String itemKey)? wanted,
  }) async {
    await reschedule();
    final native = uploads;
    if (native == null) {
      return SettingApplied(scheduleFailure: _scheduleFailure.value);
    }
    final automatic = await switchFile.isOn();
    // Off stops everything and drops it, whatever the policy is: it is not even read, so a policy
    // that cannot be read cannot keep the system's tasks going.
    final done = await NativeReconcile(uploads: native, accountKey: accountKey)
        .run(
          automatic: automatic,
          policy: automatic ? await policy() : const BackupPolicy(),
          wanted: wanted ?? this.wanted,
        );
    return SettingApplied(
      stillRunning: done.stillRunning,
      failed: done.failed,
      scheduleFailure: _scheduleFailure.value,
    );
  }
}
