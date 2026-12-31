import 'dart:async';
import 'dart:io';
import 'dart:ui' show PlatformDispatcher;

import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform, kDebugMode, visibleForTesting;
import 'package:http/http.dart' as http;
import 'package:stube_core/flutter.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart' show StubeLanguage;

import 'account_selection.dart';
import 'app_storage.dart';
import 'backup/automatic_backup.dart';
import 'backup/background_tasks.dart';
import 'backup/backup_enrollment.dart' show OpenBackupLedger, backupScopeFor;
import 'backup/backup_policy.dart' show DeviceConditions, RunOrigin;
import 'backup/backup_run_start.dart';
import 'backup/current_household.dart';
import 'backup/device_conditions.dart';
import 'backup/foreground_backup.dart' show deviceLibrarySource;
import 'backup/foreground_run.dart';
import 'backup/ledger_file.dart' show openExistingBackupLedger;
import 'backup/library_source.dart';
import 'backup/native_uploads.dart';
import 'backup/staging_space.dart';
import 'backup/stuck_notice.dart';
import 'stuck_notice_tile.dart' show stuckNoticeWords;
import 'texts/photos_texts.dart';

/// The parts of the phone and the app that the headless run reaches for. Every one is the real
/// one unless a test gives its own; nothing is opened until the run needs it.
final class HeadlessBackupParts {
  /// The real parts unless given.
  const HeadlessBackupParts({
    this.openStorage,
    this.secrets,
    this.httpClient,
    this.debugServers,
    this.source,
    this.conditions,
    this.stagingSpace,
    this.nativeUploads,
    this.tasks,
    this.openLedger = openExistingBackupLedger,
    this.currentHousehold,
    this.clock,
    this.sleep,
    this.stuckNotice = const MethodChannelStuckNotice(),
  });

  /// Opens the app's private folder; [openPhotosStorage] when null.
  final Future<AppStorage> Function()? openStorage;

  /// Where refresh tokens are kept; the platform keystore when null.
  final SecretStore? secrets;

  /// The transport of every request; one of its own when null (closed when the run is over).
  final http.Client? httpClient;

  /// Whether plain-http servers on loopback are allowed; true in debug builds when null.
  final bool? debugServers;

  /// The phone's library.
  final LibrarySource? source;

  /// The network and battery now.
  final Future<DeviceConditions> Function()? conditions;

  /// The free space of the staging volume.
  final StagingSpaceBridge? stagingSpace;

  /// The system's background uploads (the platform's own when null).
  final NativeUploads? nativeUploads;

  /// The platform's one-shot schedule (iOS: `BGTaskScheduler`), asked for the next run at the start
  /// of each one. Null where the platform keeps its own schedule (Android), so nothing here is
  /// specific to a platform: the iOS entry passes it.
  final BackgroundTasks? tasks;

  /// Opens the account's existing ledger.
  final OpenBackupLedger openLedger;

  /// The household the account is bound to now; asked of the server when null.
  final Future<String?> Function()? currentHousehold;

  /// A clock for the run, for tests.
  final DateTime Function()? clock;

  /// A sleep for the run, for tests.
  final Future<void> Function(Duration)? sleep;

  /// The phone's side of the notice for a stuck backup.
  final StuckNoticePlatform stuckNotice;
}

/// What the headless engine does for a task the system started (mobile-apps 16.1, A34): the same
/// scheduled run for a refresh, a backup and an upload wake. It opens the app's folder, restores
/// the accounts and runs the backup of the account the person has selected (the only signed-in one
/// when none is selected), handing chunks to the system's uploads; it asks for no prompt, signs
/// nobody out and writes nothing the app's own start would not.
///
/// True when the task is done as far as it can be: the run took everything it could, or stopped
/// for a reason that is the person's or the network's to change (backup off, no account, a setup
/// that is missing, unfinished or not for this account, a household the server could not be asked
/// for, a policy that waits for Wi-Fi or the charger, a server that asked to wait). False when it
/// should be tried again: the phone's storage or accounts could not be read (the keystore, an
/// account lock or the account file of the selected account, or of the only one, included), or the
/// run failed. A task the system took back ([cancel], at any moment from the start) is false
/// whatever else happened; one the person yielded is made true by the caller.
Future<bool> runScheduledBackup(
  BackgroundTaskKind kind, {
  required Future<void> cancel,
  HeadlessBackupParts parts = const HeadlessBackupParts(),
}) async {
  // Once the system has taken the task back, nothing it did counts as done, whatever the outcome
  // (the person's "Back up now" is made done by the caller, which knows it was a yield).
  var takenBack = false;
  unawaited(cancel.then((_) => takenBack = true));
  final done = await _runScheduledBackup(kind, cancel, parts);
  return done && !takenBack;
}

Future<bool> _runScheduledBackup(
  BackgroundTaskKind kind,
  Future<void> cancel,
  HeadlessBackupParts parts,
) async {
  final client = parts.httpClient ?? http.Client();
  try {
    final storage = await (parts.openStorage ?? openPhotosStorage)();
    final folder = storage.accounts;
    if (folder is! AccountFolderGranted) return false;
    final base = folder.base;
    final serversFile = FileServerStorage(storage.serversFile);
    final registry = (parts.debugServers ?? kDebugMode)
        ? ServerRegistry.debug(httpClient: client, storage: serversFile)
        : ServerRegistry.release(httpClient: client, storage: serversFile);
    await registry.load();
    final sessions = AccountSessions(
      base: base,
      secrets: parts.secrets ?? FlutterSecretStore(),
      hooks: const AccountSignOutHooks.none(),
      httpClient: client,
    );
    final restored = await sessions.restore(registry.servers);
    if (restored.storage != RestoreStorage.ok) return false;
    final chosen = await _selectedAccount(base, restored);
    final session = chosen.session;
    // The system's requests are one-shot: this run asks for the next one before it starts (a wake of
    // an upload session is not a scheduled task and asks for nothing). No account: nothing to keep.
    // An account that could not be read now keeps the schedule as it is: it may come back.
    final tasks = parts.tasks;
    if (tasks != null && kind != BackgroundTaskKind.uploadEvents) {
      if (session != null) {
        await keepScheduledFor(session, base, tasks);
      } else if (!chosen.tryAgain) {
        await _cancelSchedule(tasks);
      }
    }
    // Signed out or switched since the app was last open.
    if (session == null && !chosen.tryAgain) {
      try {
        await parts.stuckNotice.cancel();
      } on Object {
        // The app's next start takes it back.
      }
    }
    if (session == null) return !chosen.tryAgain;
    return await runScheduledBackupFor(session, base, client, cancel, parts);
  } on Object {
    return false;
  } finally {
    if (parts.httpClient == null) client.close();
  }
}

Future<AccountChoice> _selectedAccount(
  Directory base,
  RestoreResult restored,
) async {
  final store = AccountSelection(File('${base.path}/selection.json'));
  final stored = await store.load();
  if (!store.hasLoaded) throw const SelectionUnavailable();
  return chooseAccount(restored, stored.account);
}

/// The account a headless run is for, or why there is none.
typedef AccountChoice = ({AccountSession? session, bool tryAgain});

/// [chooseSession] over what [AccountSessions.restore] found, and whether having no session is
/// the phone's to put right (try again) or the person's (done): the chosen account, or the only one
/// when none is selected, that the keystore, the account lock or the account file made unavailable
/// is worth another try; one that is signed out, refused or unknown to the servers needs the
/// person.
@visibleForTesting
AccountChoice chooseAccount(RestoreResult restored, String? selected) {
  final session = chooseSession(restored.sessions, selected);
  if (session != null) return (session: session, tryAgain: false);
  final candidates = [
    for (final account in restored.unavailable)
      if (selected == null || account.record.accountKey == selected) account,
  ];
  final onlyAccount =
      selected != null ||
      (restored.sessions.isEmpty &&
          restored.signedOut.isEmpty &&
          candidates.length == 1);
  final retry = onlyAccount && candidates.any((a) => _worthRetrying(a.reason));
  return (session: null, tryAgain: retry);
}

bool _worthRetrying(UnavailableReason reason) => switch (reason) {
  UnavailableReason.accountLocked ||
  UnavailableReason.lockUnavailable ||
  UnavailableReason.keystoreUnavailable ||
  UnavailableReason.storageUnavailable => true,
  UnavailableReason.serverNotConfigured ||
  UnavailableReason.recordInvalid ||
  UnavailableReason.issuerMismatch ||
  UnavailableReason.endpointMismatch ||
  UnavailableReason.pendingAdopt => false,
};

/// The account a headless run is for: the selected one, or the only signed-in one when nothing is
/// selected; null when there is none to choose.
@visibleForTesting
AccountSession? chooseSession(List<AccountSession> signedIn, String? selected) {
  if (selected != null) {
    return signedIn.where((s) => s.record.accountKey == selected).firstOrNull;
  }
  return signedIn.length == 1 ? signedIn.single : null;
}

/// The run itself, for the account [session] whose folders are under [base].
@visibleForTesting
Future<bool> runScheduledBackupFor(
  AccountSession session,
  Directory base,
  http.Client client,
  Future<void> cancel,
  HeadlessBackupParts parts,
) async {
  var over = false;
  unawaited(cancel.then((_) => over = true));
  // No second account takes this one's place in an engine that serves one task.
  final never = Completer<void>().future;
  Future<void> ignoreFailure(AccountSession _) async {}
  Future<String?> Function() household(http.Client transport) =>
      parts.currentHousehold ??
      currentHouseholdReader(
        session: session,
        httpClient: transport,
        isCurrent: () => !over,
        onAuthenticationFailure: ignoreFailure,
      );
  final start = BackupRunStart(
    session: session,
    directories: AccountDirectories(base),
    source: parts.source ?? deviceLibrarySource(withoutScreen: true),
    conditions: parts.conditions ?? deviceConditionsFrom(),
    isCurrent: () => true,
    sessionEnded: never,
    onAuthenticationFailure: ignoreFailure,
    httpClient: client,
    uploadClient: client,
    currentHousehold: household(client),
    householdOver: household,
    openLedger: parts.openLedger,
    stagingSpace: parts.stagingSpace ?? const MethodChannelStagingSpaceBridge(),
    nativeUploads: parts.nativeUploads ?? platformNativeUploads(),
    clock: parts.clock,
    sleep: parts.sleep,
  );
  final durable = AccountDirectories(base)
      .durableFor(session.record.server, session.record.accountId);
  final scope = backupScopeFor(session.record.server, session.record.accountId);
  final notice = StuckNotice(durable, scope, parts.stuckNotice);
  final now = parts.clock ?? DateTime.now;
  // The language chosen for the account, or the phone's.
  StuckNoticeWords words() => stuckNoticeWords(
    PhotosTexts.inLanguage(
      StubeLanguage.ofTag(
            AccountLanguage(
              session,
              directories: AccountDirectories(base),
              httpClient: client,
            ).saved(),
          ) ??
          StubeLanguage.ofDevice(PlatformDispatcher.instance.locales),
    ).backupWords.rules,
  );
  // What the notice was last told of what waits, once something is saved.
  bool? told;
  Future<void> noticeSaved(bool waiting) async {
    try {
      await notice.saved(words(), now: now(), waiting: waiting);
    } on Object {
      // The look after the run sets it.
    }
  }

  var noted = Future<void>.value();
  try {
    final result = await start.run(
      origin: RunOrigin.scheduled,
      observer: (progress) {
        if (progress.itemsDone == 0) return;
        final waiting = stillWaits(progress);
        if (waiting == told) return;
        told = waiting;
        noted = noted.then((_) => noticeSaved(waiting));
      },
      cancel: cancel,
      // Android's task lives as long as this does. An iPhone's background time is too short
      // to wait in.
      waitForAlbums: defaultTargetPlatform == TargetPlatform.android,
    );
    return scheduledRunDone(result);
  } on BackupRunRefused {
    // Whatever the refusal says (no setup, an unfinished or foreign one, a session that ended, a
    // household the server could not be asked for or that changed, no device in the ledger), nothing
    // more can be done without the person or the network, so the task is done and not retried.
    return true;
  } finally {
    await noted;
    try {
      if (await notice.isOn()) {
        await notice.look(
          await readStuck(
            durable: durable,
            scope: scope,
            openLedger: parts.openLedger,
            source: parts.source ?? deviceLibrarySource(withoutScreen: true),
            // Listing the library takes the longest, and the time may be over.
            cancelled: () => over,
          ),
          words(),
          now: now(),
        );
      }
    } on Object {
      // The notice never fails a run.
    }
  }
}

/// Whether a scheduled run's result leaves the task done (see [runScheduledBackup]).
bool scheduledRunDone(ForegroundRunResult result) => switch (result) {
  // Backup is off, the journal could not be read, or another run holds the lock: nothing to retry.
  RunNotStarted() => true,
  RunEnded(:final stopReason) => switch (stopReason) {
    'error' || 'files-unreachable' || 'cancelled' || 'choice-changed' => false,
    _ => true,
  },
};

Future<void> _cancelSchedule(BackgroundTasks tasks) async {
  try {
    await tasks.cancel();
  } on Object {
    // The next start or run asks again; a run never fails over the schedule.
  }
}
