import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform;
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:stube_core/upload.dart';

import '../import/landing_files_adapter.dart' show LandingGuard;
import 'automatic_backup.dart';
import 'backup_enrollment.dart';
import 'backup_ledger.dart';
import 'backup_news.dart';
import 'backup_policy.dart';
import 'backup_sign_in.dart';
import 'backup_status_reader.dart';
import 'current_household.dart';
import 'existing_device_folders.dart';
import 'files_target.dart';
import 'foreground_run.dart';
import 'ledger_upload_state_store.dart';
import 'library_source.dart';
import 'media_store_bridge.dart';
import 'media_store_content.dart';
import 'media_store_platform.dart';
import 'native_chunk_handoff.dart';
import 'native_reconcile.dart';
import 'native_resends.dart';
import 'native_uploads.dart';
import 'phone_albums.dart';
import 'phone_albums_run.dart';
import 'photo_kit_content.dart';
import 'photo_manager_library_source.dart';
import 'photo_manager_platform.dart';
import 'quiesced_uploader.dart';
import 'restore_run.dart';
import 'run_progress.dart';
import 'staged_copies.dart';
import 'staging_space.dart';
import 'stube_phone_albums.dart';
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
///
/// How bytes are read is chosen here, per platform. [kit] is the plugin's own except in tests,
/// which cannot pose as an iPhone to the plugin.
///
/// Android lists through the media-store channel, because its reader needs the volume and
/// version of an item, which `photo_manager`'s ids do not carry.
///
/// A run [withoutScreen] reads the permission in a way that needs no activity.
LibrarySource deviceLibrarySource({
  PhotoKit kit = const PhotoKit(),
  bool withoutScreen = false,
}) {
  const bridge = MethodChannelMediaStoreBridge();
  final photos = PhotoManagerPlatform(kit: kit);
  return PhotoManagerLibrarySource(
    defaultTargetPlatform == TargetPlatform.android
        ? MediaStorePlatform(
            bridge,
            permissionSource: photos,
            access: withoutScreen ? bridge.access : null,
          )
        : photos,
    content: defaultTargetPlatform == TargetPlatform.iOS
        ? PhotoKitContent(kit: kit)
        : MediaStoreContent(bridge),
  );
}

/// The existing device folder a person chose to continue, and the household that choice was
/// made under (mobile-apps 17.2).
///
/// It is the whole of what a continued run is allowed to touch: exactly this folder, by id
/// and by name, for exactly this household. A run built with it never makes, finds by name or
/// rebinds a folder.
final class ContinuedBackupTarget {
  /// Continues [folder] of [household] (a global household id).
  const ContinuedBackupTarget({required this.folder, required this.household});

  /// The chosen folder, with the id and the name it had when it was chosen.
  final ExistingDeviceFolder folder;

  /// The household the folder was chosen in.
  final String household;
}

/// One device's foreground backup run, assembled from what the signed-in account and this phone
/// provide (mobile-apps 14.2, 18.1).
///
/// It binds, once, everything a run needs to the same account and the same device: the account's
/// session (its token, its server, its Files and sharing calls and its uploader), the device's
/// ledger, the account's durable folder (staging copies and the run lock; derived from the
/// session's own account, never handed in) and the phone's library.
///
/// **Policy and conditions.** The policy is read once at the start of a run and holds for that
/// whole run: a changed setting counts from the next run. The device conditions (network,
/// battery, power) are read live: the run asks again whenever it decides to start or continue
/// work, so a phone that leaves wifi or starts saving battery stops or pauses the run.
///
/// **The end of the session.** [sessionEnded] completes when the session stops being the active
/// one (a sign-out, another account, a server switch). A run that is starting never gets going
/// afterwards, and one that is under way ends as `account-switched` without opening or
/// sending anything more; [isCurrent] is the poll behind it, and the requests of the run send
/// no token once it is false.
///
/// **Continuing a folder.** With [continuing] the run goes on with a folder that exists
/// already instead of making one (mobile-apps 17.2). The device must already be bound to
/// exactly that folder and to that household in its ledger; otherwise the run ends as
/// `folder-changed` or `household-changed` before anything is asked of the server, and it never
/// ensures, creates or rebinds a folder. After the gates (policy, conditions) and inside the
/// run's lock, the run confirms the session's current household is the chosen one and then reads
/// the folder's files with [ExistingDeviceFolderFinder.readHashes], which holds the folder to its
/// id and name and to being private. Anything short of a whole list (a different household, a
/// session that ended, a renamed or shared folder, a failing page) ends the run before a
/// resource is read. Without [continuing] the run is the ordinary one, unchanged.
///
/// It decides nothing about when to run: a caller starts [run] for a person's "Back up now" or a
/// scheduled turn, and ends it with [run]'s `cancel`. It sets up nothing either: the device
/// must already be enrolled ([BackupEnrolled]).
final class ForegroundBackup {
  /// Assembles the run of [enrolled]'s device for [session].
  ///
  /// The ledger must be the one of this session's account on its server and [enrolled]'s device
  /// id must be a plain folder name; otherwise this is an [ArgumentError] and nothing was
  /// built. [directories] is the app's account folders: the run's folder is
  /// `directories.durableFor(session.record.server, session.record.accountId)`, so it can only
  /// be the signed-in account's own. [isCurrent] says whether [session] is still the active
  /// session and [sessionEnded] completes (or fails) when it stops being so; see the class
  /// documentation. [policy] is read once per run, [conditions] while it runs.
  ///
  /// [httpClient] carries the Files and sharing calls and [uploadClient] the uploads (the SDK's
  /// `uploadHttpClient` bounds their connect phase); the caller closes both. [stagingSpace]
  /// answers how much room the staging folder's volume has left. [clock], [sleep] and
  /// [makeDirectory] are parameters for tests.
  ForegroundBackup({
    required this.session,
    required this.enrolled,
    required this.directories,
    required this.source,
    required this.conditions,
    required this.policy,
    this.savedPolicy,
    this.since = _allTime,
    this.albums = _allPhotos,
    this.sharedAlbums = _allPhotos,
    this.savedChoiceHolds,
    required this.isCurrent,
    required this.sessionEnded,
    required this.onAuthenticationFailure,
    required http.Client httpClient,
    required http.Client uploadClient,
    BackupSignIn? signIn,
    this.stagingSpace = const MethodChannelStagingSpaceBridge(),
    this.chunkReserveBytes = 0,
    this.nativeUploads,
    this.handOver = true,
    this.clock,
    this.sleep,
    this.makeDirectory = _createRecursively,
    this.continuing,
    this.lockSteps,
  }) : signIn = signIn ?? BackupSignIn(),
       _transport = httpClient,
       _uploadTransport = uploadClient,
       durable = directories.durableFor(
         session.record.server,
         session.record.accountId,
       ),
       _staging = backupStagingDirectory(
         directories.durableFor(
           session.record.server,
           session.record.accountId,
         ),
         enrolled.deviceId,
       ) {
    final scope = backupScopeFor(
      session.record.server,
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

  /// The app's account folders.
  final AccountDirectories directories;

  /// The signed-in account's durable folder on this phone, derived from [directories].
  final Directory durable;

  /// The phone's library.
  final LibrarySource source;

  /// The network, battery and power state now; a run asks again before every item.
  final Future<DeviceConditions> Function() conditions;

  /// The person's backup policy; a run reads it once, when it starts.
  final BackupPolicy Function() policy;

  /// The policy as it is saved now, for the scheduled run's handoff: asked before every chunk the
  /// run hands to the system, so a change of the network rule during the run counts for the next
  /// chunk. `null` from it (the record is gone or unreadable): nothing new is handed over. Without
  /// it the handoff keeps the policy the run started with. Everything else of the run (start day,
  /// folder, whether videos are scanned) is the policy read at its start.
  final Future<BackupPolicy?> Function()? savedPolicy;

  /// The first day of the backup (`null`: all time); a run reads it once, when it starts, like
  /// [policy]. What is dated before it is not scanned, staged or sent.
  final DateTime? Function() since;

  /// The ids of the albums to back up, or `null` for all photos; read once per run.
  final Set<String>? Function() albums;

  /// The ids of the ticked iCloud Shared Albums, or `null` for none; read with [albums].
  final Set<String>? Function() sharedAlbums;

  /// Whether what is saved still asks for the albums a run started with; a run asks before it
  /// starts anything new. Null where nothing can change them.
  final Future<bool> Function(Set<String>? albums)? savedChoiceHolds;

  static DateTime? _allTime() => null;
  static Set<String>? _allPhotos() => null;

  /// Whether [session] is still the active one.
  final bool Function() isCurrent;

  /// Completes, or fails, when [session] stops being the active one.
  final Future<void> sessionEnded;

  /// Ends the account after the server confirmed it no longer accepts the session.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// The watch on this run's requests, over both transports: a server that refuses a
  /// refreshed sign-in ends the run and signs nobody out.
  final BackupSignIn signIn;

  final http.Client _transport;
  final http.Client _uploadTransport;

  /// The transport of the Files and sharing calls.
  late final http.Client httpClient = signIn.watching(_transport);

  /// The transport of the uploads.
  late final http.Client uploadClient = signIn.watching(_uploadTransport);

  /// The free space of the staging folder's volume.
  final StagingSpaceBridge stagingSpace;

  /// Room kept back for the chunk copies the system's sessions are handed ([nativeChunkReserveBytes]
  /// for a run that hands chunks over): one reserve for all of the account's sessions, because the
  /// platform limits the account, not a session.
  final int chunkReserveBytes;

  /// The system's background uploads (iPhone), or null where there are none. With them a scheduled
  /// run hands its appends to the system ([NativeChunkHandoff]) after bringing the system's chunks in
  /// line with the person's policy ([NativeReconcile]), and a run the person started stops the
  /// system's task of an item before it sends the item itself ([QuiescedResumableUploader]).
  final NativeUploads? nativeUploads;

  /// Whether a scheduled run hands its chunks to [nativeUploads]. A run in the open app sends
  /// them itself, so that what it sends is added to Files before it ends, and leaves alone what
  /// the system is sending.
  final bool handOver;

  /// A clock for the run, for tests.
  final DateTime Function()? clock;

  /// How the run waits, for tests.
  final Future<void> Function(Duration)? sleep;

  /// How the staging folder is made, for tests.
  final Future<void> Function(Directory directory) makeDirectory;

  /// The existing folder this run continues, or `null` for an ordinary run.
  final ContinuedBackupTarget? continuing;

  /// What a continued run does inside the run's lock, before its work and after its end
  /// (`ForegroundRun.lockSteps`); `null` for every other run.
  final RunLockSteps? lockSteps;

  static Future<void> _createRecursively(Directory directory) =>
      directory.create(recursive: true);

  final Directory _staging;

  /// Set by [run] when the server had not processed yet what that run sent for an album: looks
  /// again a few times, ending early when [stop] completes. It holds neither the ledger nor,
  /// while waiting, the lock, so it is the caller's to start once the run is reported.
  Future<void> Function(Future<void> stop)? get lookAgain => _lookAgain;
  Future<void> Function(Future<void> stop)? _lookAgain;

  /// Runs once for [origin] (an explicit run ignores battery saver; see
  /// [BackupPolicy.decide]) and reports how it goes to [observer], in order, until its last
  /// report. [cancel] ends it early, and so does the end of the session ([sessionEnded]).
  /// Another run of the account that holds the lock is [RunNotStarted]; the session having
  /// ended, before or while the run starts, or the device not being in the ledger, is an error
  /// before anything is read or sent (a staging folder may already exist, empty).
  Future<ForegroundRunResult> run({
    RunOrigin origin = RunOrigin.explicit,
    RunObserver? observer,
    Future<void>? cancel,
  }) async {
    var over = false;
    final ended = Completer<void>();
    void end() {
      over = true;
      if (!ended.isCompleted) ended.complete();
    }

    unawaited(sessionEnded.then((_) => end(), onError: (Object _) => end()));
    void requireActive() {
      if (over || !isCurrent()) {
        throw StateError('the account session has ended');
      }
    }

    requireActive();
    final ledger = enrolled.ledger;
    final deviceId = enrolled.deviceId;
    final devices = await ledger.devices();
    requireActive();
    if (!devices.any((d) => d.id == deviceId)) {
      throw const LedgerUnknownDevice();
    }
    await makeDirectory(_staging);
    requireActive();
    final files = FilesBackupClient.forSession(
      session,
      httpClient: httpClient,
      isCurrent: isCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
    );
    final sharing = SharingClient.forSession(
      session,
      httpClient: httpClient,
      isCurrent: isCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
    );
    final target = FilesTarget(
      files: files,
      sharing: sharing,
      ledger: ledger,
      deviceId: deviceId,
      pinnedFolder: continuing?.folder.id,
      pinnedHousehold: continuing?.household,
    );
    final chosen = continuing;
    final copies = StagedCopies(_staging, deviceId: deviceId);
    final native = nativeUploads;
    final accountKey = nativeAccountKey(
      backupScopeFor(session.record.server, session.record.accountId),
    );
    NativeChunkHandoff? handoff;
    final automatic = AutomaticBackupSwitch(
      durable,
      backupScopeFor(session.record.server, session.record.accountId),
    );
    Future<bool> wanted(String itemKey) =>
        stillUploading(ledger, deviceId, itemKey, sharedAlbums());
    final reconcile = native == null
        ? null
        : NativeReconcile(uploads: native, accountKey: accountKey);
    var chunkBytes = defaultUploadChunkBytes;
    if (origin == RunOrigin.scheduled) {
      // Nothing runs by itself that the person did not turn on, whoever sends the bytes.
      if (!await automatic.isOn()) {
        // Off: everything the system holds stops and goes, and this run hands nothing over.
        await reconcile?.run(
          automatic: false,
          policy: policy(),
          wanted: wanted,
        );
        return const RunNotStarted();
      }
    }
    if (native != null && handOver && origin == RunOrigin.scheduled) {
      final now = await conditions();
      requireActive();
      chunkBytes = nativeChunkBytesFor(now);
      // What the system holds is brought in line with the person's choices before it gets more.
      // What could not be (a task that does not stop, a move that failed) is left as it is and gets
      // nothing new in this run; with no readable journal the run hands nothing over at all.
      final reconciled = await reconcile!.run(
        automatic: true,
        policy: policy(),
        wanted: wanted,
      );
      requireActive();
      if (reconciled.journalUnreadable) return const RunNotStarted();
      handoff = NativeChunkHandoff(
        uploads: native,
        accountKey: accountKey,
        server: session.server.origin,
        accessToken: _handoffToken,
        freshToken: _freshHandoffToken,
        resends: NativeResends(File('${durable.path}/sign-in-resends.json')),
        policy: savedPolicy ?? () async => policy(),
        automatic: automatic.isOn,
        signedOut: _handoffSignedOut,
        held: reconciled.held,
      );
    }
    final picked = albums();
    final holds = savedChoiceHolds;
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
        pinnedFolder: chosen?.folder.id,
        uploaderFor: (store) {
          final inner = accountUploader(
            session: session,
            httpClient: uploadClient,
            isCurrent: isCurrent,
            onAuthenticationFailure: onAuthenticationFailure,
            store: store,
            chunkBytes: chunkBytes,
            handoff: handoff?.call,
          );
          if (handoff != null) return NativeHandoffUploader(inner, handoff);
          if (native != null) {
            return QuiescedResumableUploader(
              inner,
              native,
              accountKey,
              leaveRunning: !handOver,
            );
          }
          return inner;
        },
      ),
      verifyFolder: target.verifyDeviceFolder,
      // A scheduled run has a few seconds or minutes of the system's time: it does not sit out a
      // server's `Retry-After` or a lost network, it leaves the item (its retry time is kept in the
      // ledger) and ends, and the next run goes on.
      networkWait: origin == RunOrigin.scheduled
          ? Duration.zero
          : const Duration(minutes: 10),
      maxInRunWait: origin == RunOrigin.scheduled
          ? Duration.zero
          : const Duration(minutes: 2),
      continuedFolder: chosen == null
          ? null
          : _continuedReader(
              chosen,
              ExistingDeviceFolderFinder(
                files: files,
                sharing: sharing,
                isCurrent: isCurrent,
              ),
            ),
      policy: policy(),
      since: since(),
      albums: picked,
      sharedAlbums: sharedAlbums(),
      stillChosen: holds == null ? () async => true : () => holds(picked),
      // Where the system holds the chunks, a changed network rule is followed by the session
      // each chunk goes into: it is handed over and sent when that network is there.
      savedPolicy: handoff == null
          ? savedPolicy
          : () async {
              final saved = await savedPolicy?.call();
              return saved == null
                  ? null
                  : BackupPolicy(
                      cellular: policy().cellular,
                      pauseOnBatterySaver: saved.pauseOnBatterySaver,
                      onlyWhileCharging: saved.onlyWhileCharging,
                      includeVideos: saved.includeVideos,
                    );
            },
      signIn: signIn,
      conditions: conditions,
      lockFile: backupLockFile(durable),
      freeBytes: freeBytesOf(
        _staging,
        bridge: stagingSpace,
        reserve: handoff != null ? nativeChunkReserveBytes : chunkReserveBytes,
      ),
      observer: tellingBackupNews(observer, session.record.accountKey),
      lockSteps: _thenPhoneAlbums(
        origin,
        ledger,
        deviceId,
        () => _checkRestore(ledger, deviceId, files),
        Future.any([?cancel, ended.future]),
      ),
      clock: clock,
      sleep: sleep,
    ).run(origin: origin, cancel: cancel, accountSwitched: ended.future);
  }

  // Once a run has taken everything there was, the phone's albums follow what is backed up, still
  // under the run's lock so that one run at a time writes their record. A run that was interrupted
  // may have had no time for it, so the next one does it first. What fails is tried again by a
  // later run; the backup itself does not depend on it.
  RunLockSteps _thenPhoneAlbums(
    RunOrigin origin,
    BackupLedger ledger,
    String deviceId,
    Future<void> Function() checkRestore,
    Future<void> stop,
  ) {
    var told = false;
    void tell() => told = true;
    unawaited(stop.then((_) => tell(), onError: (Object _) => tell()));
    // What was backed up before this run: only what it sent itself is worth waiting for.
    Set<String>? earlier;
    _lookAgain = null;
    final scope = backupScopeFor(
      session.record.server,
      session.record.accountId,
    );
    StubePhoneAlbumRemote remote(
      bool Function() stopped, [
      Future<void>? cancel,
    ]) => StubePhoneAlbumRemote.forSession(
      session,
      httpClient: httpClient,
      isCurrent: () => !stopped() && isCurrent(),
      onAuthenticationFailure: onAuthenticationFailure,
      cancel: cancel,
    );
    Future<String> deviceName() async =>
        (await ledger.devices()).firstWhere((d) => d.id == deviceId).name;
    Future<Set<String>> appear(
      Map<String, String> uploaded,
      bool Function() over, [
      Future<void>? cancel,
    ]) async {
      return appearPhoneAlbums(
        durable: durable,
        scope: scope,
        source: source,
        uploaded: () async => uploaded,
        deviceName: await deviceName(),
        remote: remote(over, cancel),
        stopped: over,
      );
    }

    return RunLockSteps(
      readAgain: _outOfAlbums,
      before: () async {
        await lockSteps?.before?.call();
        // Before the run reads the ledger: what a restore lost is waiting again when it does.
        await checkRestore();
        if (continuing == null) await _readMixupsAgain(ledger, deviceId);
        try {
          final uploaded = await ledger.uploadedHashes(deviceId);
          earlier = uploaded.keys.toSet();
          if (continuing != null || uploaded.isEmpty) return;
          final status = await ledger.readStatus(
            deviceId,
            listLimit: 0,
            includeVideos: policy().includeVideos,
          );
          if (status.lastRunCompleted || !await _mayAsk(origin)) return;
          await appear(uploaded, () => told || !isCurrent(), stop);
        } on Object {
          // Said nowhere: the run itself goes on, and albums follow after it or before the next.
        }
      },
      after: (ended, {required withVideos, required stopped}) async {
        await lockSteps?.after?.call(
          ended,
          withVideos: withVideos,
          stopped: stopped,
        );
        // A refused destination or session must not cause a network request.
        // Publish only completed scans and known interruptions during scanning.
        final reportable = switch (ended.stopReason) {
          null ||
          'no-library-access' ||
          'library-scan-failed' ||
          'waiting-for-original' ||
          'waiting-for-location' ||
          'waiting-for-space' ||
          'cannot-open' ||
          'system-full' => true,
          _ => false,
        };
        if (reportable && !stopped() && isCurrent()) {
          await _report(origin, ledger, deviceId, stopped);
        }
        // One item that cannot be read does not keep the others out of their albums.
        final read = switch (ended.stopReason) {
          null || 'waiting-for-original' || 'waiting-for-location' => true,
          _ => false,
        };
        if (!read || stopped()) return;
        bool over() => stopped() || !isCurrent();
        try {
          final uploaded = await ledger.uploadedHashes(deviceId);
          final chosen = albums();
          final missing = await appear(uploaded, over);
          final known = earlier;
          if (known == null) return;
          final fresh = {
            for (final id in missing)
              if (!known.contains(id)) id: uploaded[id]!,
          };
          if (fresh.isEmpty) return;
          final name = await deviceName();
          _lookAgain = (stop) {
            var told = false;
            unawaited(stop.then((_) => told = true));
            return lookAgainForPhoneAlbums(
              durable: durable,
              scope: scope,
              source: source,
              missing: fresh,
              chosen: chosen,
              deviceName: name,
              remote: remote(() => told, stop),
              stop: Future.any([stop, sessionEnded.catchError((Object _) {})]),
              stopped: () => !isCurrent(),
              sleep: sleep,
            );
          };
        } on Object {
          // Said nowhere: the next run goes on where this one got to.
        }
      },
    );
  }

  // Builds before this one took whatever file iOS gave for a shared item. Once per account, the
  // items that show it are read again; from then on every read is checked. The file is written
  // last, so an interrupted look is made again.
  Future<void> _readMixupsAgain(BackupLedger ledger, String deviceId) async {
    final looked = File('${durable.path}/shared-files-checked');
    if (looked.existsSync()) return;
    final mixed = await ledger.sharedMixups(deviceId);
    if (mixed.isNotEmpty) {
      await _outOfAlbums(mixed);
      await ledger.readSharedAgain(deviceId, mixed);
    }
    await looked.writeAsString('1', flush: true);
  }

  // So that the right file goes into the phone album once it is sent.
  Future<void> _outOfAlbums(Set<String> localIds) async {
    try {
      await PhoneAlbumRecord.of(durable).unsent(localIds);
    } on PhoneAlbumsUnreadable {
      // No album is filled from a record that cannot be read either.
    }
  }

  // Whether the person's rules let a run of [origin] use the network now.
  Future<bool> _mayAsk(RunOrigin origin) async {
    final saved = savedPolicy;
    final rules = saved == null ? policy() : await saved();
    return rules != null &&
        rules.decide('photo', await conditions(), origin: origin) ==
            BackupDecision.proceed;
  }

  Future<void> _report(
    RunOrigin origin,
    BackupLedger ledger,
    String deviceId,
    bool Function() stopped,
  ) async {
    bool current() => !stopped() && isCurrent();
    try {
      final device = (await ledger.devices()).singleWhere(
        (d) => d.id == deviceId,
      );
      final status = await ledger.readStatus(
        deviceId,
        listLimit: 0,
        includeVideos: policy().includeVideos,
      );
      if (origin == RunOrigin.scheduled &&
          !await AutomaticBackupSwitch(
            durable,
            backupScopeFor(session.record.server, session.record.accountId),
          ).isOn()) {
        return;
      }
      if (!await _mayAsk(origin)) return;
      final client = OwnerAlbumContentsClient(
        session: session,
        httpClient: LandingGuard(
          isCurrent: current,
          timeout: const Duration(seconds: 3),
        ).wrap(httpClient),
        isCurrent: current,
        onAuthenticationFailure: onAuthenticationFailure,
      );
      await client.reportPhoneBackup(
        device.household,
        PhotosPhoneBackup(
          deviceId: deviceId,
          observedMs: (clock ?? DateTime.now)().millisecondsSinceEpoch,
          lastCompletedMs: status.lastCompletedRun?.millisecondsSinceEpoch,
          completed: status.lastRunCompleted,
          done: status.done,
          failed: status.failed,
          queued: status.queued,
          skipped: status.leftOut,
          unreadShared: status.unreadShared,
        ),
      );
    } on Object {
      // The next run sends a fresh snapshot, even after an offline run or an older server.
    }
  }

  // Under the run's lock, so one check of the account runs at a time.
  Future<void> _checkRestore(
    BackupLedger ledger,
    String deviceId,
    FilesBackupClient files,
  ) async {
    // A continued backup reads the chosen folder itself and sends into no other; the check
    // comes with the first ordinary run.
    if (continuing != null) return;
    await checkRestoreOf(
      session: session,
      httpClient: httpClient,
      isCurrent: isCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
      files: files,
      ledger: ledger,
      deviceId: deviceId,
      durable: durable,
      phone: () => readPhoneContents(
        source,
        includeVideos: policy().includeVideos,
        since: since(),
        albums: albums(),
        sharedAlbums: sharedAlbums(),
      ),
    );
  }

  /// Whether the ledger still has [itemKey] as an item being uploaded: a chunk of anything else is a
  /// second copy of a photo nobody asks to back up.
  static Future<bool> stillUploading(
    BackupLedger ledger,
    String deviceId,
    String itemKey,
    Set<String>? sharedAlbums,
  ) async {
    final ({String localId, String resource}) key;
    try {
      key = ItemKeyCodec.decode(itemKey);
    } on FormatException {
      return false;
    }
    final row = await ledger.asset(
      AssetKey(
        deviceId: deviceId,
        localId: key.localId,
        resource: key.resource,
      ),
    );
    return row != null &&
        row.status == 'uploading' &&
        !fromUntickedAlbum(row, sharedAlbums);
  }

  /// The account's access token for a chunk handed to the system: null only when the account is
  /// signed out (or this session is no longer the active one); a refresh that failed for another
  /// reason throws, which ends the handing over without blaming a photo.
  Future<String?> _handoffToken() async {
    if (!isCurrent()) return null;
    final token = await session.tokens.accessTokenFor();
    if (token != null) return token;
    if (!isCurrent() || session.tokens.serverConfirmedRevocation) return null;
    if (await session.tokens.presence() == TokenPresence.absent) return null;
    throw StateError('no access token right now');
  }

  /// [_handoffToken] after a refresh made for it, with the time it is good until. A refresh that
  /// could not happen throws: resending the refused token would only wake the app again.
  Future<({String token, DateTime? until})?> _freshHandoffToken() async {
    if (!isCurrent()) return null;
    if (await session.tokens.refresh() == null) {
      if (await _handoffSignedOut()) return null;
      throw StateError('no renewed access token right now');
    }
    final token = await _handoffToken();
    if (token == null) return null;
    return (token: token, until: session.tokens.accessTokenExpiresAt);
  }

  /// Whether the account is confirmed signed out: the server revoked the session, or no tokens are
  /// kept. A session that is merely not the active one any more is not.
  Future<bool> _handoffSignedOut() async {
    if (session.tokens.serverConfirmedRevocation) return true;
    return await session.tokens.presence() == TokenPresence.absent;
  }

  // The household the session is in now must be the chosen one before the folder is listed; a
  // household that cannot be told is a stop, never a guess.
  Future<DeviceFolderHashes> Function() _continuedReader(
    ContinuedBackupTarget chosen,
    ExistingDeviceFolderFinder finder,
  ) {
    final household = currentHouseholdReader(
      session: session,
      httpClient: httpClient,
      isCurrent: isCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
    );
    return () async {
      final String? now;
      try {
        now = await household();
      } on Object catch (error) {
        // The reader answers `null` for a session that ended; anything it throws is the server.
        return DeviceFolderHashesUnknown(
          DeviceFoldersProblem.unavailable,
          wait: serverAskedWait(error),
        );
      }
      if (now != chosen.household) {
        return const DeviceFolderHashesUnknown(
          DeviceFoldersProblem.sessionChanged,
        );
      }
      return finder.readHashes(chosen.folder);
    };
  }
}
