import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

import 'backup/account_scope.dart';
import 'backup/backup_enrollment.dart';
import 'backup/backup_ledger.dart';
import 'backup/backup_policy.dart';
import 'backup/backup_registration.dart';
import 'backup/backup_run_start.dart';
import 'backup/first_run_launcher.dart';
import 'backup/ledger_file.dart';
import 'backup/library_source.dart';
import 'backup/run_progress.dart';
import 'backup/staging_space.dart';
import 'photos_backup_onboarding.dart';
import 'photos_backup_onboarding_library.dart';
import 'photos_backup_onboarding_ports.dart';

/// The onboarding of one signed-in account, composed (mobile-apps 17.1): the real adapters of
/// [library], the real [BackupRegistrar], and the first run through [BackupRunStart.prepare] and
/// a [FirstRunLauncher]. [ports] is what `PhotosBackupOnboarding` takes; [launcher] is where the
/// host watches the run after the flow left setup.
///
/// Building a host calls nothing: no prompt, no read of the library, no network, nothing on disk.
///
/// **One account, one session.** The host is for [session]'s account only. Its registrar refuses
/// any other scope, and a session that is not current, before anything is made; a closed host
/// refuses both; and every launch is guarded by the session and the account through the launcher
/// (see [FirstRunLauncher]).
///
/// **Closing counts as the session ending for a registration.** [close] makes the host's own
/// predicate false, and the registrar (and the client it sends through) asks that one, not
/// [isCurrent] alone: a registration waiting for the household or for a Files call stops at the
/// next of its existing checks, with no further disk, request or run, its lock released and an
/// unfinished setup left for the next host to continue. The launcher has its own [close], which
/// refuses a preparation and cancels a run that goes.
///
/// **The access is asked once, in one place.** Registration and the start go through
/// [submissionUnderLiveAccess] (see [composeBackupOnboardingPorts]); the same function is the
/// launcher's last look after the run is prepared and before it starts, so access that grew while
/// the preparation was held (selected items became everything) refuses the launch with
/// [OnboardingAccessBroadened], the ledger released, nothing started and the device still
/// registered. The flow then asks the person and starts again without registering twice.
///
/// **What runs is what was confirmed.** The policy and start day are those the registrar persisted
/// and `prepare` reads back (see [BackupRunStart]); nothing of the submission but the account and
/// the access reaches the run.
///
/// It is not wired into `AppRoot` and starts no run by itself.
final class PhotosBackupOnboardingHost {
  /// A host for [session]. [library] gives access, count and settings; [source] is the library
  /// the run reads; [observer] hears the run (such as the status controller's `runObserver`).
  /// The rest is handed to [BackupRegistrar] and [BackupRunStart].
  PhotosBackupOnboardingHost({
    required this.session,
    required this.directories,
    required this.library,
    required LibrarySource source,
    required Future<DeviceConditions> Function() conditions,
    required this.isCurrent,
    required Future<void> sessionEnded,
    required this.onAuthenticationFailure,
    required this.httpClient,
    required http.Client uploadClient,
    required this.currentHousehold,
    RunObserver? observer,
    this._suggestedName,
    OpenBackupLedger openLedger = openExistingBackupLedger,
    StagingSpaceBridge stagingSpace = const MethodChannelStagingSpaceBridge(),
    DateTime Function()? clock,
    Future<void> Function(Duration)? sleep,
  }) : scope = backupScopeFor(session.record.server, session.record.accountId) {
    final start = BackupRunStart(
      session: session,
      directories: directories,
      source: source,
      conditions: conditions,
      isCurrent: isCurrent,
      sessionEnded: sessionEnded,
      onAuthenticationFailure: onAuthenticationFailure,
      httpClient: httpClient,
      uploadClient: uploadClient,
      currentHousehold: currentHousehold,
      openLedger: openLedger,
      stagingSpace: stagingSpace,
      clock: clock,
      sleep: sleep,
    );
    launcher = FirstRunLauncher(
      scope: scope,
      prepare: start.prepare,
      beforeStart: (submission) async {
        await submissionUnderLiveAccess(library, submission);
      },
      isCurrent: isCurrent,
      sessionEnded: sessionEnded,
      observer: observer,
    );
  }

  /// The signed-in account.
  final AccountSession session;

  /// The app's account folders.
  final AccountDirectories directories;

  /// The onboarding adapters over the phone's library and settings.
  final PhotosBackupOnboardingLibrary library;

  /// Whether [session] is still the active one.
  final bool Function() isCurrent;

  /// Ends the account after the server confirmed it no longer accepts the session.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// The transport of the Files and sharing calls.
  final http.Client httpClient;

  /// The id of the household the account is bound to now.
  final Future<String?> Function() currentHousehold;

  /// The account and server this host is for.
  final AccountScope scope;

  /// The first run's lifecycle: its state, progress and terminal result, for whoever shows it.
  late final FirstRunLauncher launcher;

  final String Function(AccountScope scope)? _suggestedName;
  var _closed = false;

  /// Whether the session still counts *and* the host is open: what a registration checks at every
  /// step it already takes, so closing stops it there.
  bool _current() => !_closed && isCurrent();

  BackupRegistrar? _registrarFor(AccountScope _) {
    if (_closed) return null;
    return BackupRegistrar(
      session: session,
      directories: directories,
      isCurrent: _current,
      onAuthenticationFailure: onAuthenticationFailure,
      httpClient: _GuardedClient(httpClient, _current),
      currentHousehold: currentHousehold,
    );
  }

  /// The ports of the onboarding flow. Building them calls nothing.
  late final PhotosBackupOnboardingPorts ports = composeBackupOnboardingPorts(
    library: library,
    registrarFor: _registrarFor,
    startFirstRun: startFirstRunThrough(launcher),
    suggestedName: _suggestedName,
  );

  /// Stops a preparation or run that goes, waits for its ledger to be closed, and refuses what
  /// comes after. Safe to call again.
  Future<void> close() {
    _closed = true;
    return launcher.close();
  }
}

/// A client that sends nothing once [isCurrent] says no: the Files calls of a registration are
/// several requests behind one call, and a closed host must not send the rest.
final class _GuardedClient extends http.BaseClient {
  _GuardedClient(this._inner, this._isCurrent);

  final http.Client _inner;
  final bool Function() _isCurrent;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    if (!_isCurrent()) {
      throw http.ClientException('the onboarding was closed', request.url);
    }
    return _inner.send(request);
  }
}
