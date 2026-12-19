import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:stube_core/upload.dart';

import 'backup_enrollment.dart';
import 'backup_policy.dart';
import 'files_target.dart';
import 'foreground_run.dart';
import 'ledger_errors.dart';
import 'library_source.dart';
import 'media_store_bridge.dart';
import 'media_store_content.dart';
import 'photo_manager_library_source.dart';
import 'photo_manager_platform.dart';
import 'run_progress.dart';
import 'staged_copies.dart';
import 'staging_space.dart';
import 'upload_pipeline.dart';

/// The one lock file of an account's backup runs, in the account's durable folder, so every
/// isolate and process of the app that backs the account up meets at the same file.
File backupLockFile(Directory durable) => File('${durable.path}/backup.lock');

/// Where [deviceId]'s staged copies live: a folder of its own below the account's durable
/// folder, so no other device or account ever reads or deletes them.
///
/// A [deviceId] that is not a plain folder name (empty, `.`, `..`, or holding a path separator)
/// is an [ArgumentError]; the id never reaches the file system as a path.
Directory backupStagingDirectory(Directory durable, String deviceId) {
  if (deviceId.isEmpty ||
      deviceId == '.' ||
      deviceId == '..' ||
      deviceId.contains('/') ||
      deviceId.contains(r'\') ||
      deviceId.contains('\u0000')) {
    throw ArgumentError('the device id is not a folder name');
  }
  return Directory('${durable.path}/backup-staging/$deviceId');
}

/// The phone's own photo and video library, read through `photo_manager` (and, on Android, the
/// media-store channel) as the Photos app reads it everywhere else. It asks for nothing when
/// it is built; a run asks the platform for the permission it already holds and never prompts.
LibrarySource deviceLibrarySource() => PhotoManagerLibrarySource(
  const PhotoManagerPlatform(),
  content: MediaStoreContent(const MethodChannelMediaStoreBridge()),
);

/// One device's foreground backup run, assembled from what the signed-in account and this phone
/// provide (mobile-apps 14.2, 18.1).
///
/// It binds, once, everything a run needs to the same account and the same device: the account's
/// session (its token, its server, its Files and sharing calls and its uploader), the device's
/// ledger, the account's durable folder (staging copies and the run lock) and the phone's
/// library. A run takes the policy and the device conditions as they are when it starts.
///
/// It decides nothing about when to run: a caller starts [run] for a person's "Back up now" or a
/// scheduled turn, and ends it with [run]'s `cancel` or `accountSwitched`. It sets up nothing
/// either: the device must already be enrolled ([BackupEnrolled]).
final class ForegroundBackup {
  /// Assembles the run of [enrolled]'s device for [session].
  ///
  /// The ledger must be the one of this session's account on its server and [enrolled]'s device
  /// id must be a plain folder name; otherwise this is an [ArgumentError] and nothing was
  /// built. [durable] is the account's durable folder on this phone. [isCurrent] says whether
  /// [session] is still the active session; once it is not, [run] refuses to start and the
  /// requests of a run that is under way send no token. [policy] and [conditions] are read when
  /// a run starts and while it runs.
  ///
  /// [httpClient] carries the Files and sharing calls and [uploadClient] the uploads (the SDK's
  /// `uploadHttpClient` bounds their connect phase); the caller closes both. [stagingSpace]
  /// answers how much room the staging folder's volume has left. [clock] and [sleep] are
  /// parameters for tests.
  ForegroundBackup({
    required this.session,
    required this.enrolled,
    required this.durable,
    required this.source,
    required this.conditions,
    required this.policy,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    required this.httpClient,
    required this.uploadClient,
    this.stagingSpace = const MethodChannelStagingSpaceBridge(),
    this.clock,
    this.sleep,
  }) : _staging = backupStagingDirectory(durable, enrolled.deviceId) {
    final scope = backupScopeFor(
      session.server.origin,
      session.record.accountId,
    );
    if (enrolled.ledger.scope != scope) {
      throw ArgumentError('the ledger belongs to another account or server');
    }
  }

  /// The signed-in account.
  final AccountSession session;

  /// The enrolled device and its ledger.
  final BackupEnrolled enrolled;

  /// The account's durable folder on this phone.
  final Directory durable;

  /// The phone's library.
  final LibrarySource source;

  /// The network, battery and power state now.
  final Future<DeviceConditions> Function() conditions;

  /// The person's backup policy now.
  final BackupPolicy Function() policy;

  /// Whether [session] is still the active one.
  final bool Function() isCurrent;

  /// Ends the account after the server confirmed it no longer accepts the session.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// The transport of the Files and sharing calls.
  final http.Client httpClient;

  /// The transport of the uploads.
  final http.Client uploadClient;

  /// The free space of the staging folder's volume.
  final StagingSpaceBridge stagingSpace;

  /// A clock for the run, for tests.
  final DateTime Function()? clock;

  /// How the run waits, for tests.
  final Future<void> Function(Duration)? sleep;

  final Directory _staging;

  /// Runs once for [origin] (an explicit run ignores battery saver; see
  /// [BackupPolicy.decide]) and reports how it goes to [observer], in order, until its last
  /// report. [cancel] and [accountSwitched] end it early. Another run of the account that holds
  /// the lock is [RunNotStarted]; the signed-in session having ended, or the device not being in
  /// the ledger, is an error before anything is read, staged or sent.
  Future<ForegroundRunResult> run({
    RunOrigin origin = RunOrigin.explicit,
    RunObserver? observer,
    Future<void>? cancel,
    Future<void>? accountSwitched,
  }) async {
    if (!isCurrent()) {
      throw StateError('the account session has ended');
    }
    final ledger = enrolled.ledger;
    final deviceId = enrolled.deviceId;
    if (!(await ledger.devices()).any((d) => d.id == deviceId)) {
      throw const LedgerUnknownDevice();
    }
    await _staging.create(recursive: true);
    final target = FilesTarget(
      files: FilesBackupClient.forSession(
        session,
        httpClient: httpClient,
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      ),
      sharing: SharingClient.forSession(
        session,
        httpClient: httpClient,
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      ),
      ledger: ledger,
      deviceId: deviceId,
    );
    final copies = StagedCopies(_staging, deviceId: deviceId);
    return ForegroundRun(
      ledger: ledger,
      deviceId: deviceId,
      source: source,
      copies: copies,
      pipeline: UploadPipeline(
        ledger: ledger,
        deviceId: deviceId,
        copies: copies,
        linker: target,
        uploaderFor: (store) => accountUploader(
          session: session,
          httpClient: uploadClient,
          isCurrent: isCurrent,
          onAuthenticationFailure: onAuthenticationFailure,
          store: store,
        ),
      ),
      verifyFolder: target.verifyDeviceFolder,
      policy: policy(),
      conditions: conditions,
      lockFile: backupLockFile(durable),
      freeBytes: freeBytesOf(_staging, bridge: stagingSpace),
      observer: observer,
      clock: clock,
      sleep: sleep,
    ).run(origin: origin, cancel: cancel, accountSwitched: accountSwitched);
  }
}
