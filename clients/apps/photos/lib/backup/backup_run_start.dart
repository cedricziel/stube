import 'dart:async';

import 'package:flutter/foundation.dart' show setEquals;
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

import 'backup_enrollment.dart';
import 'backup_ledger.dart';
import 'backup_policy.dart';
import 'backup_problem.dart';
import 'backup_registration.dart';
import 'backup_sign_in.dart';
import 'continue_completion.dart';
import 'covered_library.dart';
import 'existing_device_folders.dart';
import 'foreground_backup.dart';
import 'foreground_run.dart';
import 'ledger_file.dart';
import 'library_source.dart';
import 'native_uploads.dart';
import 'run_progress.dart';
import 'staging_space.dart';

/// Why a run was not prepared. A refusal happens before the library, Files, an upload, the
/// staging folder or a run was touched (what it did do is the household question and, once the
/// earlier checks passed, the opening of the existing ledger; see [BackupRunStart]), and it
/// carries no name, path, id or server message.
enum BackupRunRefusal {
  /// The signed-in session ended (a sign-out, another account, a server switch).
  sessionEnded,

  /// There is no setup record: the device was never set up here for this account.
  setupMissing,

  /// The setup was started and not finished; it is continued by registering again.
  setupUnfinished,

  /// The person turned backup off.
  turnedOff,

  /// The setup record is not one this build wrote for this account and server.
  setupUnreadable,

  /// The household cannot be told: the session is bound to none, or the server did not name one.
  householdUnknown,

  /// The server gave no answer when asked for the household, so a later try may work. Nothing
  /// was opened.
  serverUnreachable,

  /// The household of the setup, the ledger device, the session and the server do not agree.
  householdChanged,

  /// The setup has no device in a ledger of this account.
  enrollmentMissing,

  /// The ledger cannot give one device of this account (several, another account's, unreadable).
  enrollmentUnresolved,

  /// The setup record names another device than the ledger's.
  deviceMismatch,

  /// The ledger's device has no private folder in Files, though its setup is complete.
  folderMissing,

  /// A Continue was asked for and the setup is not a pending Continue: a new device's, or one that
  /// is finished.
  continueNotPending,

  /// The pending Continue names a folder, by id and name, that is not the one the ledger's device
  /// is bound to and named after.
  continueFolderMismatch,

  /// The setup record on disk is not the pending Continue this run was prepared from (changed,
  /// replaced, finished or gone since), found under the run's lock before any work.
  continueChanged,

  /// The pending Continue on disk is not the one the caller confirmed: another account, folder
  /// (id or name), policy, start day or household. Found before the household was asked, the
  /// ledger opened or anything else was touched.
  continueBindingMismatch,

  /// The caller's `cancel` completed while the run was being prepared (the household was still
  /// being asked): nothing was opened, read or changed.
  cancelled,
}

/// What a person confirmed for a Continue, in the engine's own types: the pending Continue a run
/// is prepared from must be exactly this one (see [BackupRunStart.prepareContinuingToComplete]).
final class ContinueBinding {
  /// A confirmed Continue of [folder] for the account [scope], with [policy] and [since], into
  /// [household] (a global household id).
  const ContinueBinding({
    required this.scope,
    required this.folder,
    required this.policy,
    required this.since,
    required this.household,
    this.albums,
    this.sharedAlbums,
  });

  /// The account and server.
  final AccountScope scope;

  /// The folder, with the id and name it was chosen under.
  final ExistingDeviceFolder folder;

  /// The confirmed policy.
  final BackupPolicy policy;

  /// The confirmed start day, or `null` for all time.
  final DateTime? since;

  /// The household the choice was made in.
  final String household;

  /// The confirmed albums, or `null` for all photos.
  final Set<String>? albums;

  /// The confirmed ticks of iCloud Shared Albums, or `null` for none.
  final Set<String>? sharedAlbums;

  bool _matches(AccountScope actual, BackupSetup setup) {
    final chosen = setup.continueFolder;
    final other = setup.since;
    return scope == actual &&
        household == setup.household &&
        chosen != null &&
        chosen.id == folder.id &&
        chosen.name == folder.name &&
        setEquals(albums, setup.albums) &&
        setEquals(sharedAlbums, setup.sharedAlbums) &&
        policy.cellular == setup.policy.cellular &&
        policy.pauseOnBatterySaver == setup.policy.pauseOnBatterySaver &&
        policy.onlyWhileCharging == setup.policy.onlyWhileCharging &&
        policy.includeVideos == setup.policy.includeVideos &&
        (since == null
            ? other == null
            : other != null && since!.isAtSameMomentAs(other));
  }
}

/// A run that was not prepared.
final class BackupRunRefused implements Exception {
  /// Refused for [refusal].
  const BackupRunRefused(this.refusal);

  /// Why.
  final BackupRunRefusal refusal;

  @override
  String toString() => 'BackupRunRefused(${refusal.name})';
}

/// A prepared run and the ledger it holds open: [close] when it is over, unused included.
final class PreparedBackup {
  /// [backup] of the account [scope], over a ledger that [release] closes. [completion] holds
  /// what a Continue prepared to finish decided after its run.
  PreparedBackup({
    required this.scope,
    required this.backup,
    required this.release,
    this.completion,
  });

  /// The outcome of the run for a Continue prepared to finish, or `null`.
  final ContinueCompletionRecorder? completion;

  /// The account and server the run is for, the ones its record and ledger were checked against.
  final AccountScope scope;

  /// The foreground backup, with the confirmed policy and start day captured.
  final ForegroundBackup backup;

  /// Closes the ledger; [close] calls it once.
  final Future<void> Function() release;

  Future<void>? _closing;

  /// Releases the ledger; safe to call again.
  Future<void> close() => _closing ??= release();
}

/// Prepares the run of the device registration set up (mobile-apps 17.1): what the person
/// confirmed, kept in the account's durable folder, is what the run is given.
///
/// **Everything must agree before anything happens.** The setup record must be there, finished,
/// readable and of this account and server (`readBackupSetup`); its device must be the one device
/// of the account's ledger on this phone and have its private folder; and the household of the
/// record, the ledger's device, the session and the server (asked through [currentHousehold]) must
/// be the same, none of them blank. Any other answer is a [BackupRunRefused] before the library
/// was asked, a request went to Files or an upload, the staging folder or a run row was made, and
/// before anything of the account was created (not even its folder). Two things are done on the
/// way and are not undone by a refusal: the server is asked which household the account is
/// bound to (one read request through [currentHousehold]), and, once the record and that answer
/// agree, the existing ledger is opened, which may upgrade an older schema in place or roll back
/// SQLite's journal (see `openExistingBackupLedger`); it is never created. The checks that need no
/// ledger come first, so a refusal that does not depend on it never opens it.
///
/// **Captured once, but the network rule.** The policy and start day are read from the record while
/// preparing and handed to [ForegroundBackup] as they were; a record changed afterwards counts
/// from the next preparation. The one exception is what the scheduled run's handoff to the system
/// reads before every chunk: the policy as the record holds it then (a gone or unreadable record
/// hands over nothing new), so a change to Wi-Fi only counts from the next chunk. Videos switched
/// off during a run are left to the next run.
///
/// **The session is guarded across every await.** [isCurrent] and [sessionEnded] are checked after
/// each step; a ledger opened by then is closed again before the refusal is thrown.
///
/// **A pending Continue** (mobile-apps 17.2) is prepared by [prepareContinuing] and run by
/// [runContinuing], never by [prepare] and [run], which refuse it as an unfinished setup. It is
/// built from what #1164 persisted and the existing ledger only: the record must be a pending
/// Continue of this account (its folder's id and name are the device's), and the ledger must hold
/// exactly that device, in the household of the record, the session and the server, bound to
/// exactly that folder and named after it. A device with no folder is refused, not given one;
/// nothing is ever created, bound or finished here, so the record stays pending. The run's
/// [ForegroundBackup] gets the folder and household as its explicit continued target.
///
/// It starts nothing by itself: [prepare] only builds, [run] builds, runs once and releases the
/// ledger. Who calls it, and when, is the caller's.
final class BackupRunStart {
  /// A start for [session]. [directories] gives the account's durable folder; [currentHousehold]
  /// asks the server which household the account's token is bound to; [openLedger] opens the
  /// existing ledger (it must never create one). The rest is handed to [ForegroundBackup].
  BackupRunStart({
    required this.session,
    required this.directories,
    required this.source,
    required this.conditions,
    required this.isCurrent,
    required this.sessionEnded,
    required this.onAuthenticationFailure,
    required this.httpClient,
    required this.uploadClient,
    required this.currentHousehold,
    this.householdOver,
    this.openLedger = openExistingBackupLedger,
    this.stagingSpace = const MethodChannelStagingSpaceBridge(),
    this.nativeUploads,
    this.handOver = true,
    this.clock,
    this.sleep,
    this.temporaryToken,
  });

  /// The signed-in account.
  final AccountSession session;

  /// The app's account folders.
  final AccountDirectories directories;

  /// The phone's library.
  final LibrarySource source;

  /// The network, battery and power state now.
  final Future<DeviceConditions> Function() conditions;

  /// Whether [session] is still the active one.
  final bool Function() isCurrent;

  /// Completes, or fails, when [session] stops being the active one.
  final Future<void> sessionEnded;

  /// Ends the account after the server confirmed it no longer accepts the session.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// The transport of the Files and sharing calls.
  final http.Client httpClient;

  /// The transport of the uploads.
  final http.Client uploadClient;

  /// The id of the household the account is bound to now (`currentHouseholdReader`), or `null`.
  final Future<String?> Function() currentHousehold;

  /// [currentHousehold] over a given transport, for the read before the run: with it that read
  /// is watched like the run's own requests (see [BackupSignIn]).
  final Future<String?> Function() Function(http.Client httpClient)?
  householdOver;

  /// How long the server has to answer the question for the household: a connection to a host
  /// that is away can hang for minutes.
  static const answerWithin = Duration(seconds: 15);

  /// Opens the existing ledger of the account.
  final OpenBackupLedger openLedger;

  /// The free space of the staging volume.
  final StagingSpaceBridge stagingSpace;

  /// The system's background uploads (iPhone), or null where there are none; see
  /// [ForegroundBackup.nativeUploads].
  final NativeUploads? nativeUploads;

  /// See [ForegroundBackup.handOver].
  final bool handOver;

  /// A clock for the run, for tests.
  final DateTime Function()? clock;

  /// How the run waits, for tests.
  final Future<void> Function(Duration)? sleep;

  /// The name of the temporary file a finished record is written through, for tests.
  final String Function()? temporaryToken;

  /// Checks everything and builds the run, or throws [BackupRunRefused]. The caller closes the
  /// result.
  ///
  /// With [cancel], the wait for the server's answer about the household ends when it completes
  /// and the result is [BackupRunRefusal.cancelled].
  Future<PreparedBackup> prepare({Future<void>? cancel}) =>
      _prepare(continuing: false, cancel: cancel);

  /// Like [prepare], for the device of a pending Continue (see the class documentation).
  Future<PreparedBackup> prepareContinuing({Future<void>? cancel}) =>
      _prepare(continuing: true, cancel: cancel);

  /// Like [prepareContinuing], and the run it builds also finishes the setup record when it was
  /// a full success (see [continueLockSteps]); [PreparedBackup.completion] says what became of
  /// it. Nothing else can finish a Continue.
  ///
  /// With [binding] the pending Continue read here, the very record this run captures and is
  /// judged against under the lock, must be exactly what [binding] says (account, folder id and
  /// name, policy, start day, household); anything else is
  /// [BackupRunRefusal.continueBindingMismatch], before the household was asked, the ledger
  /// opened or anything touched. There is no earlier read to race with.
  Future<PreparedBackup> prepareContinuingToComplete({
    ContinueBinding? binding,
    Future<void>? cancel,
  }) => _prepare(
    continuing: true,
    completing: true,
    binding: binding,
    cancel: cancel,
  );

  Future<PreparedBackup> _prepare({
    required bool continuing,
    bool completing = false,
    ContinueBinding? binding,
    Future<void>? cancel,
  }) async {
    var over = false;
    unawaited(
      sessionEnded.then((_) => over = true, onError: (Object _) => over = true),
    );
    void requireActive() {
      if (over || !isCurrent()) {
        throw const BackupRunRefused(BackupRunRefusal.sessionEnded);
      }
    }

    bool active() => !over && isCurrent();
    requireActive();
    final record = session.record;
    final scope = backupScopeFor(record.server, record.accountId);
    final bound = record.household;
    if (bound == null || bound.trim().isEmpty) {
      throw const BackupRunRefused(BackupRunRefusal.householdUnknown);
    }

    final durable = directories.durableFor(record.server, record.accountId);
    final BackupSetup? setup;
    try {
      setup = await readBackupSetup(durable, scope);
    } on BackupSetupUnreadable {
      throw const BackupRunRefused(BackupRunRefusal.setupUnreadable);
    }
    requireActive();
    if (setup == null) {
      throw const BackupRunRefused(BackupRunRefusal.setupMissing);
    }
    if (setup.off) {
      throw const BackupRunRefused(BackupRunRefusal.turnedOff);
    }
    final target = setup.continueFolder;
    if (continuing) {
      if (setup.state != BackupSetupState.pending || target == null) {
        throw const BackupRunRefused(BackupRunRefusal.continueNotPending);
      }
      if (binding != null && !binding._matches(scope, setup)) {
        throw const BackupRunRefused(BackupRunRefusal.continueBindingMismatch);
      }
    } else if (setup.state != BackupSetupState.complete) {
      throw const BackupRunRefused(BackupRunRefusal.setupUnfinished);
    }

    final signIn = BackupSignIn();
    final read =
        householdOver?.call(signIn.watching(httpClient)) ?? currentHousehold;
    String? served;
    try {
      served = await _unlessCancelled(read().timeout(answerWithin), cancel);
    } on BackupRunRefused {
      rethrow;
    } on Exception catch (error) {
      requireActive();
      if (signIn.refused) {
        // The run starts so that it records why it stops; nothing more reaches the server.
        served = bound;
      } else if (_unanswered(error)) {
        throw const BackupRunRefused(BackupRunRefusal.serverUnreachable);
      } else {
        throw const BackupRunRefused(BackupRunRefusal.householdUnknown);
      }
    }
    requireActive();
    if (served == null || served.trim().isEmpty) {
      throw const BackupRunRefused(BackupRunRefusal.householdUnknown);
    }
    if (served != bound || served != setup.household) {
      throw const BackupRunRefused(BackupRunRefusal.householdChanged);
    }

    // Only an enrolled ledger is ours to close: the resolution already closed every other one.
    BackupLedger? owned;
    try {
      final enrollment = await resolveBackupEnrollment(
        durable: durable,
        scope: scope,
        openLedger: openLedger,
      );
      if (enrollment is BackupEnrolled) owned = enrollment.ledger;
      // A lost session wins over any answer, a refusal included.
      requireActive();
      switch (enrollment) {
        case BackupNotEnrolled():
          throw const BackupRunRefused(BackupRunRefusal.enrollmentMissing);
        case BackupEnrollmentUnresolved():
          throw const BackupRunRefused(BackupRunRefusal.enrollmentUnresolved);
        case BackupEnrolled():
          if (enrollment.deviceId != setup.deviceId) {
            throw const BackupRunRefused(BackupRunRefusal.deviceMismatch);
          }
          // Read again, because the household and the folder are the row's: the ledger may
          // have changed since the enrollment saw it, and it must still be exactly this device.
          final List<DeviceRow> rows;
          try {
            rows = await enrollment.ledger.devices();
          } on Object {
            requireActive();
            throw const BackupRunRefused(BackupRunRefusal.enrollmentUnresolved);
          }
          requireActive();
          if (rows.length != 1 || rows.single.id != enrollment.deviceId) {
            throw const BackupRunRefused(BackupRunRefusal.enrollmentUnresolved);
          }
          final row = rows.single;
          if (row.household.trim().isEmpty || row.household != served) {
            throw const BackupRunRefused(BackupRunRefusal.householdChanged);
          }
          final folder = row.rootFolderId;
          if (folder == null || folder.trim().isEmpty) {
            throw const BackupRunRefused(BackupRunRefusal.folderMissing);
          }
          if (continuing && (folder != target!.id || row.name != target.name)) {
            throw const BackupRunRefused(
              BackupRunRefusal.continueFolderMismatch,
            );
          }
          final ledger = enrollment.ledger;
          final captured = setup;
          final recorder = completing ? ContinueCompletionRecorder() : null;
          final backup = ForegroundBackup(
            signIn: signIn,
            session: session,
            enrolled: enrollment,
            directories: directories,
            source: source,
            conditions: conditions,
            policy: () => setup!.policy,
            savedPolicy: () => savedBackupPolicy(durable, scope),
            since: () => setup!.since,
            albums: () => setup!.albums,
            sharedAlbums: () => setup!.coveredShared,
            savedChoiceHolds: (albums) async {
              try {
                final saved = await readBackupSetup(durable, scope);
                // Turned off: nothing more is to be sent.
                return saved == null ||
                    (!saved.off &&
                        setEquals(saved.albums, albums) &&
                        setEquals(saved.sharedAlbums, setup!.sharedAlbums));
              } on BackupSetupUnreadable {
                // No new choice can be read: the run keeps the one it was prepared with.
                return true;
              }
            },
            isCurrent: isCurrent,
            sessionEnded: sessionEnded,
            onAuthenticationFailure: onAuthenticationFailure,
            httpClient: httpClient,
            uploadClient: uploadClient,
            stagingSpace: stagingSpace,
            nativeUploads: nativeUploads,
            handOver: handOver,
            clock: clock,
            sleep: sleep,
            continuing: continuing
                ? ContinuedBackupTarget(folder: target!, household: served)
                : null,
            lockSteps: recorder == null
                ? null
                : continueLockSteps(
                    scope: scope,
                    durable: durable,
                    captured: captured,
                    ledger: ledger,
                    currentHousehold: currentHousehold,
                    confirmFolder: _finderFor(active).confirm,
                    active: active,
                    recorder: recorder,
                    temporaryToken: temporaryToken,
                    assetsOfAlbums: (albums) => assetsOfAlbums(source, albums),
                    assetsOfSharedAlbums: (albums) =>
                        assetsOfSharedAlbums(source, albums),
                    before: () async {
                      if (!active()) {
                        throw const BackupRunRefused(
                          BackupRunRefusal.sessionEnded,
                        );
                      }
                      final BackupSetup? now;
                      try {
                        now = await readBackupSetup(durable, scope);
                      } on BackupSetupUnreadable {
                        throw const BackupRunRefused(
                          BackupRunRefusal.setupUnreadable,
                        );
                      }
                      if (!active()) {
                        throw const BackupRunRefused(
                          BackupRunRefusal.sessionEnded,
                        );
                      }
                      if (now == null || !now.matches(captured)) {
                        throw const BackupRunRefused(
                          BackupRunRefusal.continueChanged,
                        );
                      }
                    },
                  ),
          );
          return PreparedBackup(
            scope: scope,
            backup: backup,
            release: ledger.close,
            completion: recorder,
          );
      }
    } on Object {
      final ledger = owned;
      if (ledger != null) {
        try {
          await ledger.close();
        } on Object {
          // The refusal is the outcome to report.
        }
      }
      rethrow;
    }
  }

  ExistingDeviceFolderFinder _finderFor(bool Function() active) =>
      ExistingDeviceFolderFinder(
        files: FilesBackupClient.forSession(
          session,
          httpClient: httpClient,
          isCurrent: active,
          onAuthenticationFailure: onAuthenticationFailure,
        ),
        sharing: SharingClient.forSession(
          session,
          httpClient: httpClient,
          isCurrent: active,
          onAuthenticationFailure: onAuthenticationFailure,
        ),
        isCurrent: active,
      );

  /// With [waitForAlbums] it returns only after [ForegroundBackup.lookAgain], for a caller that
  /// ends with the run.
  ///
  /// Prepares, runs once and releases the ledger, whatever happens. Throws [BackupRunRefused]
  /// before anything is done; the rest is what [ForegroundBackup.run] returns or throws.
  Future<ForegroundRunResult> run({
    RunOrigin origin = RunOrigin.explicit,
    RunObserver? observer,
    Future<void>? cancel,
    bool waitForAlbums = false,
  }) async {
    ForegroundBackup? ran;
    final result = await _run(
      prepare,
      origin,
      observer,
      cancel,
      ran: (backup) => ran = backup,
    );
    if (waitForAlbums) {
      await ran?.lookAgain?.call(cancel ?? Completer<void>().future);
    }
    return result;
  }

  /// Like [run], for the device of a pending Continue ([prepareContinuing]).
  Future<ForegroundRunResult> runContinuing({
    RunOrigin origin = RunOrigin.explicit,
    RunObserver? observer,
    Future<void>? cancel,
  }) => _run(prepareContinuing, origin, observer, cancel);

  /// Prepares a pending Continue, runs it once and, when the run was a full success judged
  /// under the run's own lock, finishes its setup record. Throws [BackupRunRefused] before
  /// anything is done, and a stale record under the lock the same way before the run starts;
  /// otherwise the run's [ForegroundRunResult] and what became of the record come back together.
  Future<ContinuedRun> runContinuingToCompletion({
    RunOrigin origin = RunOrigin.explicit,
    RunObserver? observer,
    Future<void>? cancel,
    ContinueBinding? binding,
  }) async {
    final prepared = await prepareContinuingToComplete(
      binding: binding,
      cancel: cancel,
    );
    try {
      final result = await prepared.backup.run(
        origin: origin,
        observer: observer,
        cancel: cancel,
      );
      return ContinuedRun(result, prepared.completion!.outcome);
    } finally {
      await prepared.close();
    }
  }

  Future<ForegroundRunResult> _run(
    Future<PreparedBackup> Function({Future<void>? cancel}) prepare,
    RunOrigin origin,
    RunObserver? observer,
    Future<void>? cancel, {
    void Function(ForegroundBackup backup)? ran,
  }) async {
    final prepared = await prepare(cancel: cancel);
    ran?.call(prepared.backup);
    try {
      return await prepared.backup.run(
        origin: origin,
        observer: observer,
        cancel: cancel,
      );
    } finally {
      await prepared.close();
    }
  }
}

/// A continued run and what became of its pending record.
final class ContinuedRun {
  /// [result] of the run and what [completion] did to the record.
  const ContinuedRun(this.result, this.completion);

  /// What the run returned.
  final ForegroundRunResult result;

  /// [ContinueCompleted] or why the record is still pending.
  final ContinueCompletion completion;
}

bool _unanswered(Exception error) =>
    error is http.ClientException ||
    error is TimeoutException ||
    error is StubeProblem &&
        (error.type == sessionRefreshUnavailable.type ||
            isServerAway(
              status: error.status,
              problemType: error.type,
              retryAfter: error.retryAfter,
            ));

/// [asking] unless [cancel] completes first: then [BackupRunRefused] with [BackupRunRefusal.cancelled]
/// and the answer, whenever it comes, is dropped.
Future<String?> _unlessCancelled(Future<String?> asking, Future<void>? cancel) {
  if (cancel == null) return asking;
  final stopped = Completer<String?>();
  unawaited(
    cancel.then(
      (_) => stopped.complete(
        Future.error(const BackupRunRefused(BackupRunRefusal.cancelled)),
      ),
      onError: (Object _) {},
    ),
  );
  return Future.any([asking, stopped.future]);
}
