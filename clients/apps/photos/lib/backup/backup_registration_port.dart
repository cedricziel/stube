import '../photos_backup_onboarding.dart';
import 'backup_registration.dart';

/// The onboarding's `registerDevice` port over [registrar]: what the person confirmed becomes
/// the registration, nothing else is read from the flow. A failure reaches the flow as a
/// [BackupRegistrationFailure], which the form shows as a failed submit that can be tried again.
Future<void> Function(BackupOnboardingSubmission submission)
registerDeviceThrough(BackupRegistrar registrar) =>
    (submission) => registrar.registerDevice(
      BackupRegistrationRequest(
        scope: submission.scope,
        deviceName: submission.choice.deviceName,
        policy: submission.choice.policy,
        since: submission.choice.since,
        albums: submission.choice.albums,
      ),
    );
