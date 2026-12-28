import 'backup/account_scope.dart';
import 'backup/backup_access.dart';
import 'backup/backup_registration.dart';
import 'backup/backup_registration_port.dart';
import 'backup/device_name.dart';
import 'backup/existing_device_folders.dart';
import 'backup/library_source.dart' show LibraryAccess;
import 'photos_backup_onboarding.dart';
import 'photos_backup_onboarding_library.dart';

/// The library can no longer be read: what the person allowed was withdrawn, or never given,
/// by the time registration or the first run was reached. Nothing was registered or started.
final class OnboardingAccessLost implements Exception {
  /// Refused under [access], which is neither full nor limited.
  const OnboardingAccessLost(this.access);

  /// What the person allows now.
  final LibraryAccess access;

  @override
  String toString() => 'OnboardingAccessLost';
}

/// A Continue was launched whose household nobody pinned: this host did not register it (so
/// nothing recorded the household the person confirmed it in), or the submission is not the one
/// that was registered. Nothing was prepared, opened or started.
final class OnboardingContinueUnbound implements Exception {
  /// The launch has no trustworthy binding.
  const OnboardingContinueUnbound();

  @override
  String toString() => 'OnboardingContinueUnbound';
}

/// The submission as the library allows it now: the live access in place of the one read when
/// the person confirmed. A narrower grant (everything to selected items, or location lost) is
/// taken as it is; a broader media grant is not, because the person confirmed with only some
/// items in view ([OnboardingAccessBroadened]). A location permission gained meanwhile is taken:
/// it only lets photos go as taken, which is what backup asks for. Throws
/// [OnboardingSessionChanged] when the account is no longer the signed-in one, and
/// [OnboardingAccessLost] when nothing can be read.
///
/// Registration, the start of the first run and the last look before a prepared run begins all
/// ask this one question.
Future<BackupOnboardingSubmission> submissionUnderLiveAccess(
  PhotosBackupOnboardingLibrary library,
  BackupOnboardingSubmission submission,
) async {
  final BackupAccess now = await library.readAccess(submission.scope);
  if (now.media != LibraryAccess.full && now.media != LibraryAccess.limited) {
    throw OnboardingAccessLost(now.media);
  }
  if (submission.access.media == LibraryAccess.limited &&
      now.media == LibraryAccess.full) {
    throw OnboardingAccessBroadened(now);
  }
  return BackupOnboardingSubmission(
    scope: submission.scope,
    choice: submission.choice,
    access: now,
  );
}

/// The onboarding flow's ports (mobile-apps 17.1), composed from what Photos has:
///
/// * access, settings and count from [library] (never prompting or reading on its own);
/// * the suggested folder name from [suggestedName], by default the platform's word
///   ([suggestedDeviceName]); a model source can replace it later;
/// * registration through the registrar [registrarFor] gives for the account, which is the
///   real [BackupRegistrar] body of `registerDevice` ([registerDeviceThrough]);
/// * the first run through [startFirstRun], which stays the caller's.
///
/// Building the ports calls nothing: no prompt, no read of the library or the device, no
/// registrar, no network. Each step runs only when the flow reaches it, and registration and the
/// first run are each preceded by a fresh look at the session and at what the person allows
/// (a read, never a prompt): after the account changed, or after access was withdrawn, nothing is
/// registered and no run is started, and the flow shows what it shows for any failed step (the
/// form stays editable and can be submitted again; a failed start can be tried again without
/// registering twice).
///
/// That look is also what the injected [startFirstRun] receives: a submission carrying the
/// access read at that moment, never the one the person saw earlier. When it is narrower (all
/// photos became selected items, or the location permission was lost) the run starts with that.
/// When it is broader, because the person confirmed with selected items in view and everything is
/// readable now, nothing is registered or started: the call throws [OnboardingAccessBroadened]
/// and the flow asks the person again, before registration with a fresh form, and after it with
/// the start offered under the new access (never registering twice).
///
/// [startFirstRun] completes when a run has been accepted for start, not when it has finished:
/// the flow waits for it to leave setup, so a launch failure is thrown for a retry, and a library
/// that takes hours to upload must not hold the flow. The host that starts the run owns the longer
/// run and its errors separately.
///
/// **Continuing an earlier backup** is offered only when [continueSession] is given (the signed-in
/// session, by identity), and then through the same registrar: the folders come from
/// [BackupRegistrar.findExistingFolders], and a Continue is [BackupRegistrar.prepareContinue]
/// after the same live look at the session and the access as a registration. A folder that can
/// no longer be continued is [OnboardingContinueFolderGone]; the session ending, Files being out
/// of reach and every other failure are the registrar's own failure, retried with the same
/// folder. No run is started for it: the setup stays pending.
///
/// [continuePrepared], when given, is told once a Continue was bound (or an earlier binding was
/// resumed): the exact [BackupContinueSubmission] and what the registrar answered, whose
/// `household` is the one the device was bound under. It is how a host pins the household the
/// person confirmed, so that a later run is judged against it and never against a lookup made
/// afterwards. It is called after the binding, never for a Continue that failed.
///
/// [startContinue], when given together with [continueSession], launches the first run of the
/// Continue just bound, with the exact submission the person confirmed (not a live-access
/// copy: the launch looks at the library itself). Without it the flow is prepare-only and
/// finishes as pending. Like [startFirstRun] it completes when a run has been accepted, and it is
/// never called for a Continue that failed to bind. It is ignored without [continueSession].
///
/// [pendingContinue], when given with [continueSession], makes the flow look for a saved, pending
/// Continue first and resume it (mobile-apps 17.2); it only reads.
PhotosBackupOnboardingPorts composeBackupOnboardingPorts({
  required PhotosBackupOnboardingLibrary library,
  required BackupRegistrar? Function(AccountScope scope) registrarFor,
  required Future<void> Function(BackupOnboardingSubmission submission)
  startFirstRun,
  String Function(AccountScope scope)? suggestedName,
  Object? continueSession,
  void Function(
    BackupContinueSubmission submission,
    BackupContinuePrepared bound,
  )?
  continuePrepared,
  Future<void> Function(BackupContinueSubmission submission)? startContinue,
  PhotosBackupPendingPorts? pendingContinue,
}) {
  return library.ports(
    continuing: continueSession == null
        ? null
        : PhotosBackupContinuePorts(
            session: continueSession,
            find: (scope) async {
              final registrar = registrarFor(scope);
              if (registrar == null) {
                return const DeviceFoldersUnknown(
                  DeviceFoldersProblem.sessionChanged,
                );
              }
              return registrar.findExistingFolders();
            },
            startContinue: startContinue,
            pending: pendingContinue,
            prepareContinue: (confirmed) async {
              // The registrar of the session this confirmation began under, taken before any
              // await: a session that replaces it meanwhile (the same account signed in again)
              // does not lend its credentials to this one, whose own session check then fails.
              final registrar = registrarFor(confirmed.scope);
              final live = await submissionUnderLiveAccess(
                library,
                BackupOnboardingSubmission(
                  scope: confirmed.scope,
                  choice: confirmed.choice,
                  access: confirmed.access,
                ),
              );
              if (registrar == null) {
                throw const BackupRegistrationFailure(
                  BackupRegistrationProblem.sessionEnded,
                );
              }
              try {
                final bound = await registrar.prepareContinue(
                  BackupContinueRequest(
                    scope: live.scope,
                    folder: confirmed.folder,
                    policy: live.choice.policy,
                    since: live.choice.since,
                    albums: live.choice.albums,
                    sharedAlbums: live.choice.sharedAlbums,
                    access: live.access,
                  ),
                );
                continuePrepared?.call(confirmed, bound);
              } on BackupRegistrationFailure catch (failure) {
                if (failure.problem ==
                        BackupRegistrationProblem.continueFolderChanged ||
                    failure.problem ==
                        BackupRegistrationProblem.folderBlocked) {
                  throw failure.setupKept
                      ? const OnboardingContinuePinned()
                      : const OnboardingContinueFolderGone();
                }
                rethrow;
              }
            },
          ),
    suggestedDeviceName: suggestedName ?? (_) => suggestedDeviceName(),
    registerDevice: (confirmed) async {
      final submission = await submissionUnderLiveAccess(library, confirmed);
      final registrar = registrarFor(submission.scope);
      if (registrar == null) {
        throw const BackupRegistrationFailure(
          BackupRegistrationProblem.sessionEnded,
        );
      }
      await registerDeviceThrough(registrar)(submission);
    },
    startFirstRun: (confirmed) async {
      await startFirstRun(await submissionUnderLiveAccess(library, confirmed));
    },
  );
}
