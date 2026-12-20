import 'backup/account_scope.dart';
import 'backup/backup_access.dart';
import 'backup/backup_registration.dart';
import 'backup/backup_registration_port.dart';
import 'backup/device_name.dart';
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
/// [startFirstRun] completes when a run has been accepted for start, not when it has finished:
/// the flow waits for it to leave setup, so a launch failure is thrown for a retry, and a library
/// that takes hours to upload must not hold the flow. The host that starts the run owns the longer
/// run and its errors separately.
PhotosBackupOnboardingPorts composeBackupOnboardingPorts({
  required PhotosBackupOnboardingLibrary library,
  required BackupRegistrar? Function(AccountScope scope) registrarFor,
  required Future<void> Function(BackupOnboardingSubmission submission)
  startFirstRun,
  String Function(AccountScope scope)? suggestedName,
}) {
  Future<void> stillAllowed(AccountScope scope) async {
    // Throws OnboardingSessionChanged when the account is no longer the signed-in one.
    final BackupAccess now = await library.readAccess(scope);
    if (now.media != LibraryAccess.full && now.media != LibraryAccess.limited) {
      throw OnboardingAccessLost(now.media);
    }
  }

  return library.ports(
    suggestedDeviceName: suggestedName ?? (_) => suggestedDeviceName(),
    registerDevice: (submission) async {
      await stillAllowed(submission.scope);
      final registrar = registrarFor(submission.scope);
      if (registrar == null) {
        throw const BackupRegistrationFailure(
          BackupRegistrationProblem.sessionEnded,
        );
      }
      await registerDeviceThrough(registrar)(submission);
    },
    startFirstRun: (submission) async {
      await stillAllowed(submission.scope);
      await startFirstRun(submission);
    },
  );
}
