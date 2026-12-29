import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

import 'backup_access.dart';
import 'backup_enrollment.dart';
import 'backup_ledger.dart';
import 'backup_policy.dart';
import 'backup_run.dart';
import 'device_folder_name.dart';
import 'existing_device_folders.dart';
import 'files_target.dart';
import 'foreground_backup.dart' show backupLockFile;
import 'ledger_file.dart';
import 'library_source.dart';

/// The setup record's file name inside an account's durable folder.
const backupSetupFileName = 'backup-setup.json';

/// What the person confirmed in the setup form, for one account.
final class BackupRegistrationRequest {
  /// A confirmed setup of a device of [scope].
  const BackupRegistrationRequest({
    required this.scope,
    required this.deviceName,
    required this.policy,
    required this.since,
    this.albums,
    this.sharedAlbums,
  });

  /// The account the device is set up for.
  final AccountScope scope;

  /// The folder name: the backup goes to `Photos/<deviceName>`.
  final String deviceName;

  /// The network, power and video policy.
  final BackupPolicy policy;

  /// Back up from this day on, or `null` for all time.
  final DateTime? since;

  /// The ids of the picked albums, or `null` for all photos.
  final Set<String>? albums;

  /// The ids of the ticked iCloud Shared Albums, or `null` for none.
  final Set<String>? sharedAlbums;
}

/// Why a registration did not finish. Nothing here carries a name, path or server message.
enum BackupRegistrationProblem {
  /// The signed-in session ended (a sign-out, another account, a server switch).
  sessionEnded,

  /// The request is for another account or server than the session's.
  otherAccount,

  /// The device name is not a folder name.
  invalidName,

  /// The household the account is bound to could not be told.
  householdUnknown,

  /// The household is not the one the session, or an earlier attempt of this setup, is bound to.
  householdChanged,

  /// A backup run, or another registration, holds the account's lock.
  backupBusy,

  /// This phone already has a device for the account; it is not replaced.
  alreadySetUp,

  /// The ledger holds several devices; none is touched.
  severalDevices,

  /// The setup record is not one this build wrote for this account; it is left as it is.
  setupUnreadable,

  /// The ledger cannot be made or opened for this account.
  ledgerUnreadable,

  /// A folder with the device's name is already in `Photos`; it is not used.
  folderNameTaken,

  /// The device folder cannot be used until something changes (shared, deleted, refused);
  /// [BackupRegistrationFailure.reason] is the fixed code.
  folderBlocked,

  /// Files could not be reached now; trying again resumes the setup.
  folderLater,

  /// A file of the setup could not be written.
  storage,

  /// The folder chosen to be continued is no longer that folder: gone, renamed, moved out of
  /// `Photos`, replaced by another of the same name, or not a name a device can have. It is never
  /// made again and never found by its name.
  continueFolderChanged,

  /// The setup under way is another kind or of another folder than this request: a new device
  /// where a Continue was started, a Continue where a new device was, another chosen folder, or
  /// a ledger that is bound to another folder. Nothing is changed or switched.
  setupModeChanged,
}

/// A registration that did not finish. What it did before stopping is safe to resume: asking
/// again with the same request continues the same device.
final class BackupRegistrationFailure implements Exception {
  /// Stopped for [problem]; [reason] is a fixed Files code for [BackupRegistrationProblem.folderBlocked]
  /// and [BackupRegistrationProblem.folderNameTaken].
  const BackupRegistrationFailure(
    this.problem, {
    this.reason,
    this.setupKept = false,
  });

  /// Why.
  final BackupRegistrationProblem problem;

  /// For a Continue whose folder no longer holds up: the setup record was already written (now or
  /// by an earlier attempt), so the setup stays pending for that folder and only that folder can be
  /// retried. False when nothing was written, and for every failure that is not about the folder.
  final bool setupKept;

  /// A fixed code, such as `backup-folder-shared`, or `null`.
  final String? reason;

  @override
  String toString() =>
      'BackupRegistrationFailure(${problem.name}'
      '${reason == null ? '' : ', $reason'})';
}

/// A device that is set up.
final class BackupRegistered {
  /// [deviceId] of [deviceName] in [household].
  const BackupRegistered({
    required this.deviceId,
    required this.deviceName,
    required this.household,
    required this.resumed,
  });

  /// The device's id in the ledger, the same on every later start.
  final String deviceId;

  /// The device name, and the name of its folder in `Photos`.
  final String deviceName;

  /// The household the backup goes into.
  final String household;

  /// An earlier, interrupted setup of this device was continued.
  final bool resumed;
}

/// What the person confirmed to continue an earlier backup: the folder they chose from the
/// folders discovery offered ([ExistingDeviceFolderFinder.find]), by its id, and the same
/// policy and start day a new device has. There is no name: the device takes the folder's.
final class BackupContinueRequest {
  /// A confirmed Continue of [folder] for [scope].
  const BackupContinueRequest({
    required this.scope,
    required this.folder,
    required this.policy,
    required this.since,
    required this.access,
    this.albums,
    this.sharedAlbums,
  });

  /// The account the device is set up for.
  final AccountScope scope;

  /// The folder the person chose, as discovery offered it.
  final ExistingDeviceFolder folder;

  /// The network, power and video policy.
  final BackupPolicy policy;

  /// Back up from this day on, or `null` for all time.
  final DateTime? since;

  /// What the app could read of the library when the person confirmed.
  final BackupAccess access;

  /// The ids of the picked albums, or `null` for all photos.
  final Set<String>? albums;

  /// The ids of the ticked iCloud Shared Albums, or `null` for none.
  final Set<String>? sharedAlbums;
}

/// A device that is bound to the folder the person chose, and whose setup is still pending: the
/// ledger is not reconciled with the folder's files yet, so no run may start. Whoever reconciles
/// finishes the setup; this only says where it stands.
final class BackupContinuePrepared {
  /// [deviceId] of [deviceName], bound to [folder], in [household].
  const BackupContinuePrepared({
    required this.deviceId,
    required this.deviceName,
    required this.household,
    required this.folder,
    required this.resumed,
  });

  /// The device's id in the ledger, the same on every later start.
  final String deviceId;

  /// The device name: the folder's name.
  final String deviceName;

  /// The household the backup goes into.
  final String household;

  /// The folder the device is bound to: confirmed just before it was bound.
  final ExistingDeviceFolder folder;

  /// An earlier, interrupted preparation of this Continue was continued.
  final bool resumed;
}

/// How far a setup got.
enum BackupSetupState {
  /// Started and not finished: the device may be in the ledger, its folder not yet.
  pending,

  /// The device is in the ledger with its private folder.
  complete,
}

/// What a setup recorded about the device: the identity it keeps and what the person confirmed.
final class BackupSetup {
  /// A record.
  const BackupSetup({
    required this.state,
    required this.deviceId,
    required this.deviceName,
    required this.household,
    required this.policy,
    required this.since,
    required this.confirmedAt,
    this.continueFolder,
    this.confirmedAccess,
    this.albums,
    this.sharedAlbums,
    this.off = false,
    this.resumeAutomatic = false,
  });

  /// Whether automatic backup was on when backup was turned off, so that turning it on brings
  /// it back. Only ever true while [off].
  final bool resumeAutomatic;

  /// Whether the person turned backup off (mobile-apps A36). The device, its folder and the
  /// ledger stay; no run starts until it is turned on again.
  final bool off;

  /// What the app could read when the person confirmed this Continue; `null` for a new device
  /// and for a record written before this was kept.
  final BackupAccess? confirmedAccess;

  /// Whether the person's part is over: a finished setup, or a Continue they confirmed, which
  /// stays pending until one clean run has matched the folder. Ask this, not [state], for
  /// anything that needs a set-up phone, so one item that never reads holds nothing back.
  bool get isConfirmed =>
      state == BackupSetupState.complete ||
      (continueFolder != null && confirmedAccess != null);

  /// The folder the person chose to continue, or `null` for a new device. A Continue is
  /// recorded in a record of its own version, which a build that does not know it cannot read, so
  /// it can never be resumed as a new device that creates or renames a folder.
  final ExistingDeviceFolder? continueFolder;

  /// Whether the setup finished.
  final BackupSetupState state;

  /// The device's id.
  final String deviceId;

  /// The confirmed device name.
  final String deviceName;

  /// The household the device backs up into.
  final String household;

  /// The confirmed policy.
  final BackupPolicy policy;

  /// The confirmed start day, or `null` for all time.
  final DateTime? since;

  /// When the person's latest confirmation was taken.
  final DateTime confirmedAt;

  /// The ids of the albums to back up, or `null` for all photos (mobile-apps A36). Empty only
  /// with [sharedAlbums]: then nothing of the person's own library is backed up.
  final Set<String>? albums;

  /// The ids of the ticked iCloud Shared Albums (mobile-apps A37), or `null` for none. Never
  /// empty.
  final Set<String>? sharedAlbums;

  /// The shared albums a run covers: all of them with all photos, else the ticked ones. The
  /// ticks stay saved with all photos, for when the person goes back to selected albums.
  Set<String>? get coveredShared =>
      albums == null ? everySharedAlbum : sharedAlbums;

  /// Whether [other] is the same record in every field: state, device, household, policy, start
  /// day, confirmation time and chosen folder (id and name).
  bool matches(BackupSetup other) =>
      state == other.state &&
      deviceId == other.deviceId &&
      deviceName == other.deviceName &&
      household == other.household &&
      policy.cellular == other.policy.cellular &&
      policy.pauseOnBatterySaver == other.policy.pauseOnBatterySaver &&
      policy.onlyWhileCharging == other.policy.onlyWhileCharging &&
      policy.includeVideos == other.policy.includeVideos &&
      since == other.since &&
      _sameAlbums(albums, other.albums) &&
      _sameAlbums(sharedAlbums, other.sharedAlbums) &&
      off == other.off &&
      resumeAutomatic == other.resumeAutomatic &&
      confirmedAt == other.confirmedAt &&
      continueFolder?.id == other.continueFolder?.id &&
      continueFolder?.name == other.continueFolder?.name &&
      confirmedAccess?.media == other.confirmedAccess?.media &&
      confirmedAccess?.location == other.confirmedAccess?.location;
}

/// The setup record is not the pending Continue that was captured: it was changed, replaced or
/// finished since.
final class BackupSetupChanged implements Exception {
  /// The record on disk is not the expected one.
  const BackupSetupChanged();

  @override
  String toString() => 'BackupSetupChanged';
}

/// The setup record exists and is not one of this account on this build.
final class BackupSetupUnreadable implements Exception {
  /// Not readable as a setup record.
  const BackupSetupUnreadable();

  @override
  String toString() => 'BackupSetupUnreadable';
}

bool _sameAlbums(Set<String>? a, Set<String>? b) =>
    a == null || b == null ? a == b : a.length == b.length && a.containsAll(b);

const _setupVersion = 1;
// A record with a choice of albums, new device or Continue. A build that does not know the
// choice cannot read it, so it never backs up everything instead.
const _albumsSetupVersion = 3;
const _continueSetupVersion = 2;

// A record that is off has a version of its own, so a build that does not know it cannot read
// it and backs nothing up.
const _offSetupVersion = 4;
const _continueMode = 'continue';

/// The setup record of [scope] in [durable]: `null` when there is none. It is read, never
/// created. A link, a folder, bytes that are not a record this build writes and a record of
/// another account or server are [BackupSetupUnreadable].
Future<BackupSetup?> readBackupSetup(
  Directory durable,
  AccountScope scope,
) async {
  final path = '${durable.path}/$backupSetupFileName';
  try {
    switch (await FileSystemEntity.type(path, followLinks: false)) {
      case FileSystemEntityType.notFound:
        return null;
      case FileSystemEntityType.file:
        break;
      default:
        throw const BackupSetupUnreadable();
    }
    final text = await File(path).readAsString();
    return _parseSetup(jsonDecode(text), scope);
  } on BackupSetupUnreadable {
    rethrow;
  } on Object {
    throw const BackupSetupUnreadable();
  }
}

/// Whether the backup in [durable] sends videos, on or off; true while nothing says otherwise.
///
/// Read at once: every read of the status asks, and waiting for the disk first would leave what
/// the screen says behind what it just learned.
bool backupIncludesVideos(Directory durable, AccountScope scope) {
  final path = '${durable.path}/$backupSetupFileName';
  try {
    if (FileSystemEntity.typeSync(path, followLinks: false) !=
        FileSystemEntityType.file) {
      return true;
    }
    final setup = _parseSetup(jsonDecode(File(path).readAsStringSync()), scope);
    return setup.policy.includeVideos;
  } on Object {
    return true;
  }
}

/// The backup policy saved in the setup record of [scope] in [durable], read now: `null` when
/// there is no record, it cannot be read (nothing is then known about what the person chose) or
/// backup is turned off.
Future<BackupPolicy?> savedBackupPolicy(
  Directory durable,
  AccountScope scope,
) async {
  try {
    final setup = await readBackupSetup(durable, scope);
    return setup == null || setup.off ? null : setup.policy;
  } on BackupSetupUnreadable {
    return null;
  }
}

BackupSetup _parseSetup(Object? json, AccountScope scope) {
  if (json is! Map<String, Object?>) throw const BackupSetupUnreadable();
  T field<T>(String key) {
    final value = json[key];
    if (value is! T) throw const BackupSetupUnreadable();
    return value;
  }

  String text(String key) {
    final value = field<String>(key);
    if (value.trim().isEmpty) throw const BackupSetupUnreadable();
    return value;
  }

  final version = field<int>('version');
  if (version != _setupVersion &&
      version != _continueSetupVersion &&
      version != _albumsSetupVersion &&
      version != _offSetupVersion) {
    throw const BackupSetupUnreadable();
  }
  if (text('server') != scope.server || text('account') != scope.account) {
    throw const BackupSetupUnreadable();
  }
  final state = BackupSetupState.values.asNameMap()[text('state')];
  if (state == null) throw const BackupSetupUnreadable();
  final policy = field<Map<String, Object?>>('policy');
  final cellular = CellularUse.values.asNameMap()[policy['cellular']];
  final pause = policy['pauseOnBatterySaver'];
  final charging = policy['onlyWhileCharging'];
  final videos = policy['includeVideos'];
  if (cellular == null ||
      pause is! bool ||
      charging is! bool ||
      videos is! bool) {
    throw const BackupSetupUnreadable();
  }
  if (!json.containsKey('since')) throw const BackupSetupUnreadable();
  final since = json['since'];
  if (since != null && since is! int) throw const BackupSetupUnreadable();
  final deviceId = text('deviceId');
  final deviceName = text('deviceName');
  if (!isDeviceId(deviceId) || !isDeviceFolderName(deviceName)) {
    throw const BackupSetupUnreadable();
  }
  Set<String> ids(String key) {
    final picked = field<List<Object?>>(key);
    if (picked.any((a) => a is! String || a.trim().isEmpty)) {
      throw const BackupSetupUnreadable();
    }
    return picked.cast<String>().toSet();
  }

  Set<String>? shared;
  if (json.containsKey('sharedAlbums')) {
    shared = ids('sharedAlbums');
    if (shared.isEmpty) throw const BackupSetupUnreadable();
  }
  Set<String>? albums;
  final off = version == _offSetupVersion;
  if (version == _albumsSetupVersion || (off && json.containsKey('albums'))) {
    albums = ids('albums');
    if (albums.isEmpty && shared == null) throw const BackupSetupUnreadable();
  } else if (json.containsKey('albums')) {
    throw const BackupSetupUnreadable();
  }
  // A new device's record has nothing of a Continue (version 1, or 3 with albums); a
  // Continue's (2, or 3 with albums) names its folder, whose name is the device's. Anything in between is not ours.
  ExistingDeviceFolder? target;
  final isContinue =
      version == _continueSetupVersion ||
      ((version == _albumsSetupVersion || off) && json.containsKey('mode'));
  if (isContinue) {
    final id = text('continueFolderId');
    if (text('mode') != _continueMode ||
        !isFilesFolderId(id) ||
        text('continueFolderName') != deviceName) {
      throw const BackupSetupUnreadable();
    }
    target = ExistingDeviceFolder(id: id, name: deviceName);
  } else if (json.containsKey('mode') ||
      json.containsKey('continueFolderId') ||
      json.containsKey('continueFolderName')) {
    throw const BackupSetupUnreadable();
  }
  BackupAccess? confirmed;
  if (isContinue && json.containsKey('access')) {
    final access = field<Map<String, Object?>>('access');
    final media = LibraryAccess.values.asNameMap()[access['media']];
    final location = access['location'];
    if (media == null || location is! bool) {
      throw const BackupSetupUnreadable();
    }
    confirmed = BackupAccess(media: media, location: location);
  }
  return BackupSetup(
    off: off,
    resumeAutomatic: off && json['resumeAutomatic'] == true,
    albums: albums,
    sharedAlbums: shared,
    confirmedAccess: confirmed,
    continueFolder: target,
    state: state,
    deviceId: deviceId,
    deviceName: deviceName,
    household: text('household'),
    policy: BackupPolicy(
      cellular: cellular,
      pauseOnBatterySaver: pause,
      onlyWhileCharging: charging,
      includeVideos: videos,
    ),
    since: since == null
        ? null
        : DateTime.fromMillisecondsSinceEpoch(since as int),
    confirmedAt: DateTime.fromMillisecondsSinceEpoch(field<int>('confirmedAt')),
  );
}

/// Makes the ledger of an account, or opens the one that is there ([createBackupLedger]).
typedef CreateBackupLedger = Future<BackupLedger> Function(
  File file,
  AccountScope scope,
);

/// Registers one device of the signed-in account on this phone (mobile-apps 17.1): the
/// device's identity and household in the ledger, its private folder `Photos/<name>` in Files,
/// and what the person confirmed, kept in the account's durable folder. It sets up nothing
/// else: no permission, no count, no screen, and it starts no backup.
///
/// **Resumable.** The device id is drawn once and written to the setup record first, so an
/// interruption at any point (before the ledger exists, between the device and its folder, with
/// the folder made and its answer lost) is continued by asking again: same id, one device, one
/// folder (its creation carries the device's key, so a lost answer is replayed). The latest
/// confirmation, name included, replaces an unfinished one.
///
/// **Never over what is there.** A finished setup, a device of the ledger without a record of
/// this setup, several devices, a record or ledger that is not this account's, and a folder
/// that already holds the name are refused and left as they are.
///
/// **Revalidated before every side effect.** The session, the request's account and the
/// household (read from the server, against the session's and any earlier attempt's) are
/// checked before anything is written, and the session again before each later step.
final class BackupRegistrar {
  /// A registrar for [session]. [directories] gives the account's durable folder, so the folder
  /// can only be the signed-in account's own. [currentHousehold] asks the server which
  /// household the account's token is bound to. [isCurrent] says whether [session] is still the
  /// active one.
  BackupRegistrar({
    required this.session,
    required this.directories,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    required this.httpClient,
    required this.currentHousehold,
    this.newDeviceId = _randomDeviceId,
    this.clock = DateTime.now,
    this.createLedger = createBackupLedger,
    this.temporaryToken = _randomToken,
  });

  /// The signed-in account.
  final AccountSession session;

  /// The app's account folders.
  final AccountDirectories directories;

  /// Whether [session] is still the active one.
  final bool Function() isCurrent;

  /// Ends the account after the server confirmed it no longer accepts the session.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// The transport of the Files and sharing calls.
  final http.Client httpClient;

  /// The id of the household the account is bound to now (`GET /api/v1/me/households`, the
  /// entry that is `current`), or `null` when there is none.
  final Future<String?> Function() currentHousehold;

  /// A new, random device id, drawn once per setup.
  final String Function() newDeviceId;

  /// The time, for the record.
  final DateTime Function() clock;

  /// How the ledger is made or opened.
  final CreateBackupLedger createLedger;

  /// A unique token for the name of the setup record's temporary file.
  final String Function() temporaryToken;

  /// The onboarding's submit port: registers the device as confirmed.
  Future<void> registerDevice(BackupRegistrationRequest request) async {
    await register(request);
  }

  /// Registers the device, or continues an unfinished setup of it. Throws
  /// [BackupRegistrationFailure] and nothing else of its own.
  Future<BackupRegistered> register(BackupRegistrationRequest request) =>
      _enter(
        scope: request.scope,
        nameOf: () => _folderNameOf(request.deviceName),
        run: (name, household, durable, requireActive) => _register(
          request: request,
          name: name,
          household: household,
          durable: durable,
          requireActive: requireActive,
        ),
      );

  /// Binds a new device to the folder the person chose to continue (mobile-apps 17.2), and
  /// leaves its setup **pending**: the ledger still has to be reconciled with the folder's files,
  /// and nothing here starts a run, marks the setup complete, or says otherwise. Throws
  /// [BackupRegistrationFailure] and nothing else of its own.
  ///
  /// The folder is selected by its id and nothing else. Just before the device is bound it is
  /// confirmed again ([ExistingDeviceFolderFinder.confirm]: still a direct child of the home
  /// `Photos`, same id and name, private to the home root), and the session and household are
  /// read again right before the device is written with that folder as its root. It never makes,
  /// renames or looks up a folder by name, on a first try or a retry: a folder that is gone is
  /// [BackupRegistrationProblem.continueFolderChanged] and the person chooses again.
  ///
  /// Asking again with the same folder resumes the same device. A setup under way that is
  /// another kind (a new device) or of another folder is [BackupRegistrationProblem.setupModeChanged],
  /// and a new-device registration over a pending Continue is refused the same way.
  Future<BackupContinuePrepared> prepareContinue(
    BackupContinueRequest request,
  ) => _enter(
    scope: request.scope,
    nameOf: () => request.folder.name,
    run: (name, household, durable, requireActive) => _prepareContinue(
      request: request,
      household: household,
      durable: durable,
      requireActive: requireActive,
    ),
  );

  /// The checks both registrations start with, and the account's lock around [run].
  Future<T> _enter<T>({
    required AccountScope scope,
    required String Function() nameOf,
    required Future<T> Function(
      String name,
      String household,
      Directory durable,
      void Function() requireActive,
    )
    run,
  }) async {
    void requireActive() {
      if (!isCurrent()) {
        throw const BackupRegistrationFailure(
          BackupRegistrationProblem.sessionEnded,
        );
      }
    }

    requireActive();
    final record = session.record;
    if (scope != backupScopeFor(record.server, record.accountId)) {
      throw const BackupRegistrationFailure(
        BackupRegistrationProblem.otherAccount,
      );
    }
    final name = nameOf();
    final household = await _servedHousehold(requireActive);
    final bound = record.household;
    if (bound == null || bound.trim().isEmpty) {
      throw const BackupRegistrationFailure(
        BackupRegistrationProblem.householdUnknown,
      );
    }
    if (bound != household) {
      throw const BackupRegistrationFailure(
        BackupRegistrationProblem.householdChanged,
      );
    }

    final Directory durable;
    try {
      await directories.create(record.server, record.accountId);
      durable = directories.durableFor(record.server, record.accountId);
      await durable.create(recursive: true);
    } on FileSystemException {
      throw const BackupRegistrationFailure(BackupRegistrationProblem.storage);
    }
    final BackupRun? lock;
    try {
      lock = await BackupRun.tryStart(backupLockFile(durable));
    } on Object {
      throw const BackupRegistrationFailure(BackupRegistrationProblem.storage);
    }
    if (lock == null) {
      throw const BackupRegistrationFailure(
        BackupRegistrationProblem.backupBusy,
      );
    }
    final T done;
    try {
      done = await run(name, household, durable, requireActive);
    } finally {
      await lock.finish();
    }
    // Closing the ledger and releasing the lock are awaits too: what was committed stays (a
    // retry resumes it), but a session that ended meanwhile is no success.
    requireActive();
    return done;
  }

  /// The household the server says the account is bound to now, or a failure: none, or a session
  /// that ended while asking.
  Future<String> _servedHousehold(void Function() requireActive) async {
    final String household;
    try {
      household = await currentHousehold() ?? '';
    } on Exception {
      throw const BackupRegistrationFailure(
        BackupRegistrationProblem.householdUnknown,
      );
    }
    requireActive();
    if (household.trim().isEmpty) {
      throw const BackupRegistrationFailure(
        BackupRegistrationProblem.householdUnknown,
      );
    }
    return household;
  }

  Future<BackupRegistered> _register({
    required BackupRegistrationRequest request,
    required String name,
    required String household,
    required Directory durable,
    required void Function() requireActive,
  }) async {
    final scope = request.scope;
    requireActive();
    await _sweepTemporaries(durable);
    BackupSetup? earlier;
    try {
      earlier = await readBackupSetup(durable, scope);
    } on BackupSetupUnreadable {
      throw const BackupRegistrationFailure(
        BackupRegistrationProblem.setupUnreadable,
      );
    }
    if (earlier != null) {
      if (earlier.state == BackupSetupState.complete) {
        throw const BackupRegistrationFailure(
          BackupRegistrationProblem.alreadySetUp,
        );
      }
      if (earlier.household != household) {
        throw const BackupRegistrationFailure(
          BackupRegistrationProblem.householdChanged,
        );
      }
      if (earlier.continueFolder != null) {
        // A Continue under way is never taken over by a new device, which would make or rename
        // a folder.
        throw const BackupRegistrationFailure(
          BackupRegistrationProblem.setupModeChanged,
        );
      }
    }
    final ledgerFile = File('${durable.path}/$backupLedgerFileName');
    BackupLedger? ledger;
    try {
      final exists =
          await FileSystemEntity.type(ledgerFile.path, followLinks: false) !=
          FileSystemEntityType.notFound;
      if (exists) {
        ledger = await _open(ledgerFile, scope);
        final before = await _ledger(ledger.devices);
        requireActive();
        _requireOurs(before, earlier, household);
      }
      final id = earlier?.deviceId ?? newDeviceId();
      if (!isDeviceId(id)) {
        throw const BackupRegistrationFailure(
          BackupRegistrationProblem.storage,
        );
      }
      requireActive();
      await _writeSetup(
        durable,
        scope,
        BackupSetupState.pending,
        id: id,
        name: name,
        household: household,
        policy: request.policy,
        since: request.since,
        albums: request.albums,
        sharedAlbums: request.sharedAlbums,
        requireActive: requireActive,
      );
      requireActive();
      ledger ??= await _open(ledgerFile, scope);
      requireActive();
      final held = await _ledger(ledger.devices);
      requireActive();
      _requireOurs(held, earlier, household);
      var resumed = earlier != null;
      var row = held.isEmpty ? null : held.single;
      if (row == null) {
        final created = ledger;
        row = await _ledger<DeviceRow>(
          () => created.registerDevice(
            id: id,
            owner: scope,
            household: household,
            name: name,
            createdAt: clock(),
          ),
        );
      } else {
        resumed = true;
      }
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
        deviceId: id,
      );
      if (row.name != name) {
        final renamed = await target.renameDevice(name);
        requireActive(); // a session that ended outranks what the call made of it
        _requireDone(renamed);
      }
      final folder = await target.ensureDeviceFolder();
      requireActive();
      _requireDone(folder);
      await _writeSetup(
        durable,
        scope,
        BackupSetupState.complete,
        id: id,
        name: name,
        household: household,
        policy: request.policy,
        since: request.since,
        albums: request.albums,
        sharedAlbums: request.sharedAlbums,
        requireActive: requireActive,
      );
      return BackupRegistered(
        deviceId: id,
        deviceName: name,
        household: household,
        resumed: resumed,
      );
    } on BackupRegistrationFailure {
      rethrow;
    } on FileSystemException {
      throw const BackupRegistrationFailure(BackupRegistrationProblem.storage);
    } finally {
      try {
        await ledger?.close();
      } on Object {
        // The registration's own outcome is the one to report.
      }
    }
  }

  Future<BackupContinuePrepared> _prepareContinue({
    required BackupContinueRequest request,
    required String household,
    required Directory durable,
    required void Function() requireActive,
  }) async {
    final scope = request.scope;
    final folder = request.folder;
    requireActive();
    await _sweepTemporaries(durable);
    BackupSetup? earlier;
    try {
      earlier = await readBackupSetup(durable, scope);
    } on BackupSetupUnreadable {
      throw const BackupRegistrationFailure(
        BackupRegistrationProblem.setupUnreadable,
      );
    }
    if (earlier != null) {
      if (earlier.state == BackupSetupState.complete) {
        throw const BackupRegistrationFailure(
          BackupRegistrationProblem.alreadySetUp,
        );
      }
      if (earlier.household != household) {
        throw const BackupRegistrationFailure(
          BackupRegistrationProblem.householdChanged,
        );
      }
      final target = earlier.continueFolder;
      if (target == null ||
          target.id != folder.id ||
          target.name != folder.name) {
        throw const BackupRegistrationFailure(
          BackupRegistrationProblem.setupModeChanged,
        );
      }
    }
    final ledgerFile = File('${durable.path}/$backupLedgerFileName');
    BackupLedger? ledger;
    try {
      final exists =
          await FileSystemEntity.type(ledgerFile.path, followLinks: false) !=
          FileSystemEntityType.notFound;
      if (exists) {
        ledger = await _open(ledgerFile, scope);
        final before = await _ledger(ledger.devices);
        requireActive();
        _requireBound(before, earlier, household, folder);
      }

      // Whether a record of this Continue is on disk: what the person is told about a folder
      // that fails depends on it.
      var kept = earlier != null;
      Future<void> confirm() async {
        try {
          await _confirmFolder(folder, requireActive);
        } on BackupRegistrationFailure catch (failure) {
          if (kept &&
              (failure.problem ==
                      BackupRegistrationProblem.continueFolderChanged ||
                  failure.problem == BackupRegistrationProblem.folderBlocked)) {
            throw BackupRegistrationFailure(
              failure.problem,
              reason: failure.reason,
              setupKept: true,
            );
          }
          rethrow;
        }
      }

      // The folder is checked as the person chose it, before anything is written for it.
      await confirm();
      final id = earlier?.deviceId ?? newDeviceId();
      if (!isDeviceId(id)) {
        throw const BackupRegistrationFailure(
          BackupRegistrationProblem.storage,
        );
      }
      await _writeSetup(
        durable,
        scope,
        BackupSetupState.pending,
        id: id,
        name: folder.name,
        household: household,
        policy: request.policy,
        since: request.since,
        albums: request.albums,
        sharedAlbums: request.sharedAlbums,
        continueFolder: folder,
        confirmedAccess: request.access,
        requireActive: requireActive,
      );
      kept = true;
      requireActive();
      ledger ??= await _open(ledgerFile, scope);
      requireActive();
      final held = await _ledger(ledger.devices);
      requireActive();
      _requireBound(held, earlier, household, folder);

      // Immediately before the device is bound: the household, and the session again.
      final served = await _servedHousehold(requireActive);
      if (served != household) {
        throw const BackupRegistrationFailure(
          BackupRegistrationProblem.householdChanged,
        );
      }
      requireActive();
      // The last await is behind us: the folder is looked at once more, exactly as it was
      // chosen, immediately before the device is bound or the preparation is reported. A folder
      // that moved, was replaced or renamed, or was shared during the checks above binds nothing
      // and reports no success, and a session that ended while it was looked at is the answer.
      await confirm();
      requireActive();
      var resumed = earlier != null;
      if (held.isEmpty) {
        final opened = ledger;
        await _ledger<DeviceRow>(
          () => opened.registerDevice(
            id: id,
            owner: scope,
            household: household,
            name: folder.name,
            createdAt: clock(),
            rootFolderId: folder.id,
          ),
        );
        requireActive();
      } else {
        resumed = true;
      }
      return BackupContinuePrepared(
        deviceId: id,
        deviceName: folder.name,
        household: household,
        folder: folder,
        resumed: resumed,
      );
    } on BackupRegistrationFailure {
      rethrow;
    } on FileSystemException {
      throw const BackupRegistrationFailure(BackupRegistrationProblem.storage);
    } finally {
      try {
        await ledger?.close();
      } on Object {
        // The registration's own outcome is the one to report.
      }
    }
  }

  /// The account's earlier device folders (`Photos/<name>`), read through this session's own
  /// Files clients ([ExistingDeviceFolderFinder.find]). It only reads and binds nothing; a
  /// session that is no longer current is [DeviceFoldersProblem.sessionChanged].
  Future<ExistingDeviceFolders> findExistingFolders() => _finder().find();

  ExistingDeviceFolderFinder _finder() => ExistingDeviceFolderFinder(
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
    isCurrent: isCurrent,
  );

  /// Confirms [folder] now, read-only, through the session's own Files clients. A session that
  /// ended outranks every other answer.
  Future<void> _confirmFolder(
    ExistingDeviceFolder folder,
    void Function() requireActive,
  ) async {
    final confirmation = await _finder().confirm(folder);
    requireActive();
    if (confirmation case DeviceFolderUnconfirmed(:final problem)) {
      throw switch (problem) {
        DeviceFoldersProblem.sessionChanged => const BackupRegistrationFailure(
          BackupRegistrationProblem.sessionEnded,
        ),
        DeviceFoldersProblem.unavailable => const BackupRegistrationFailure(
          BackupRegistrationProblem.folderLater,
        ),
        DeviceFoldersProblem.shared => const BackupRegistrationFailure(
          BackupRegistrationProblem.folderBlocked,
          reason: 'backup-folder-shared',
        ),
        DeviceFoldersProblem.unverified => const BackupRegistrationFailure(
          BackupRegistrationProblem.folderBlocked,
          reason: 'backup-folder-unverified',
        ),
        DeviceFoldersProblem.changed => const BackupRegistrationFailure(
          BackupRegistrationProblem.continueFolderChanged,
        ),
      };
    }
  }

  /// The ledger may hold at most the device of this Continue, bound to [folder]: a device of
  /// another setup, another household or another folder is somebody's and stays.
  void _requireBound(
    List<DeviceRow> held,
    BackupSetup? earlier,
    String household,
    ExistingDeviceFolder folder,
  ) {
    _requireOurs(held, earlier, household);
    if (held.isEmpty) return;
    final row = held.single;
    if (row.rootFolderId != folder.id || row.name != folder.name) {
      throw const BackupRegistrationFailure(
        BackupRegistrationProblem.setupModeChanged,
      );
    }
  }

  /// A ledger call whose failure (a database that cannot be read or written) is
  /// [BackupRegistrationProblem.ledgerUnreadable], not an exception of the database.
  Future<T> _ledger<T>(Future<T> Function() call) async {
    try {
      return await call();
    } on Object {
      throw const BackupRegistrationFailure(
        BackupRegistrationProblem.ledgerUnreadable,
      );
    }
  }

  /// Removes what an interrupted write of the setup record left: a plain file named exactly as
  /// this code names its temporary files. Anything else, a lookalike name, a link and a folder
  /// included, is somebody's and stays; nothing is followed.
  Future<void> _sweepTemporaries(Directory durable) async {
    try {
      await for (final entry in durable.list(followLinks: false)) {
        final name = entry.uri.pathSegments.lastWhere((p) => p.isNotEmpty);
        if (_setupTemporaryName.hasMatch(name) &&
            await FileSystemEntity.type(entry.path, followLinks: false) ==
                FileSystemEntityType.file) {
          await entry.delete();
        }
      }
    } on FileSystemException {
      // Left for the next attempt; the record itself is never at risk.
    }
  }

  Future<BackupLedger> _open(File file, AccountScope scope) async {
    try {
      return await createLedger(file, scope);
    } on BackupRegistrationFailure {
      rethrow;
    } on Object {
      throw const BackupRegistrationFailure(
        BackupRegistrationProblem.ledgerUnreadable,
      );
    }
  }

  /// The ledger may hold at most the device of this setup, in this household: another device, a
  /// device with no record of a setup and a device of another household are somebody's and stay.
  void _requireOurs(
    List<DeviceRow> held,
    BackupSetup? earlier,
    String household,
  ) {
    if (held.length > 1) {
      throw const BackupRegistrationFailure(
        BackupRegistrationProblem.severalDevices,
      );
    }
    if (held.isEmpty) return;
    if (earlier == null || held.single.id != earlier.deviceId) {
      throw const BackupRegistrationFailure(
        BackupRegistrationProblem.alreadySetUp,
      );
    }
    if (held.single.household != household) {
      throw const BackupRegistrationFailure(
        BackupRegistrationProblem.householdChanged,
      );
    }
  }

  void _requireDone(DeviceFolderResult result) {
    switch (result) {
      case DeviceFolderDone():
        return;
      case DeviceFolderLater():
        throw const BackupRegistrationFailure(
          BackupRegistrationProblem.folderLater,
        );
      case DeviceFolderBlocked(:final reason):
        throw BackupRegistrationFailure(
          reason == 'folder-name-taken'
              ? BackupRegistrationProblem.folderNameTaken
              : BackupRegistrationProblem.folderBlocked,
          reason: reason,
        );
    }
  }

  Future<void> _writeSetup(
    Directory durable,
    AccountScope scope,
    BackupSetupState state, {
    required String id,
    required String name,
    required String household,
    required BackupPolicy policy,
    required DateTime? since,
    required void Function() requireActive,
    ExistingDeviceFolder? continueFolder,
    BackupAccess? confirmedAccess,
    Set<String>? albums,
    Set<String>? sharedAlbums,
  }) async {
    final path = '${durable.path}/$backupSetupFileName';
    final record = _setupRecord(
      scope,
      state,
      id: id,
      name: name,
      household: household,
      policy: policy,
      since: since,
      confirmedAt: clock(),
      continueFolder: continueFolder,
      confirmedAccess: confirmedAccess,
      albums: albums,
      sharedAlbums: sharedAlbums,
    );
    await _replaceSetupFile(path, record, temporaryToken(), requireActive);
  }

  /// The trimmed name, or [BackupRegistrationProblem.invalidName] when it cannot be a folder's
  /// (the rules of the setup form, [isDeviceFolderName]).
  static String _folderNameOf(String deviceName) {
    final name = deviceName.trim();
    if (!isDeviceFolderName(name)) {
      throw const BackupRegistrationFailure(
        BackupRegistrationProblem.invalidName,
      );
    }
    return name;
  }
}

Map<String, Object?> _setupRecord(
  AccountScope scope,
  BackupSetupState state, {
  required String id,
  required String name,
  required String household,
  required BackupPolicy policy,
  required DateTime? since,
  required DateTime confirmedAt,
  required ExistingDeviceFolder? continueFolder,
  BackupAccess? confirmedAccess,
  Set<String>? albums,
  Set<String>? sharedAlbums,
  bool off = false,
  bool resumeAutomatic = false,
}) => <String, Object?>{
  'version': off
      ? _offSetupVersion
      : albums != null
      ? _albumsSetupVersion
      : continueFolder == null
      ? _setupVersion
      : _continueSetupVersion,
  if (albums != null) 'albums': albums.toList()..sort(),
  if (sharedAlbums != null) 'sharedAlbums': sharedAlbums.toList()..sort(),
  if (off && resumeAutomatic) 'resumeAutomatic': true,
  if (continueFolder != null) ...{
    'mode': _continueMode,
    'continueFolderId': continueFolder.id,
    'continueFolderName': continueFolder.name,
  },
  'state': state.name,
  'server': scope.server,
  'account': scope.account,
  'deviceId': id,
  'deviceName': name,
  'household': household,
  'policy': {
    'cellular': policy.cellular.name,
    'pauseOnBatterySaver': policy.pauseOnBatterySaver,
    'onlyWhileCharging': policy.onlyWhileCharging,
    'includeVideos': policy.includeVideos,
  },
  'since': since?.toUtc().millisecondsSinceEpoch,
  if (confirmedAccess != null)
    'access': {
      'media': confirmedAccess.media.name,
      'location': confirmedAccess.location,
    },
  'confirmedAt': confirmedAt.toUtc().millisecondsSinceEpoch,
};

/// Replaces the record at [path] in one step, through a file of its own name made only if
/// nothing is there (never through a link), removed on every other way out.
Future<void> _replaceSetupFile(
  String path,
  Map<String, Object?> record,
  String token,
  void Function() requireActive,
) async {
  final type = await FileSystemEntity.type(path, followLinks: false);
  if (type != FileSystemEntityType.notFound &&
      type != FileSystemEntityType.file) {
    throw const BackupRegistrationFailure(
      BackupRegistrationProblem.setupUnreadable,
    );
  }
  if (!_temporaryToken.hasMatch(token)) {
    throw const BackupRegistrationFailure(BackupRegistrationProblem.storage);
  }
  final temporary = File('$path.$token$_setupTemporarySuffix');
  var created = false;
  try {
    await temporary.create(exclusive: true);
    created = true;
    await temporary.writeAsString(jsonEncode(record), flush: true);
    requireActive();
    await temporary.rename(path);
  } on Object {
    // Only a file this call made is this call's to remove; a name that was already taken
    // (a file, a link, a folder) is left exactly as it was.
    try {
      if (created) await temporary.delete();
    } on Object {
      // The caller's own outcome is the one to report.
    }
    rethrow;
  }
}

/// Saves which [albums] are backed up (`null`: all photos) and which [sharedAlbums] are ticked
/// beside them, in the record that is there, and returns the record as it is now. Everything else
/// stays as it was. An older build ignores the ticked shared albums, and cannot read a choice
/// with no album of the person's own, so it never backs up more than was chosen. Throws
/// [BackupSetupChanged] when there is no record and [BackupSetupUnreadable] when it cannot be
/// read.
Future<BackupSetup> writeAlbumChoice(
  Directory durable,
  AccountScope scope,
  Set<String>? albums, {
  Set<String>? sharedAlbums,
  String Function()? temporaryToken,
}) async {
  final shared = sharedAlbums == null || sharedAlbums.isEmpty
      ? null
      : sharedAlbums;
  if (albums != null && albums.isEmpty && shared == null) {
    throw ArgumentError('a choice of albums holds at least one');
  }
  return _changeSetup(
    durable,
    scope,
    (setup) => (
      albums: albums,
      sharedAlbums: shared,
      policy: setup.policy,
      off: setup.off,
      resumeAutomatic: setup.resumeAutomatic,
    ),
    temporaryToken,
  );
}

/// Saves the network and charger rules, as [writeAlbumChoice] saves the albums.
Future<BackupSetup> writeBackupRules(
  Directory durable,
  AccountScope scope, {
  required CellularUse cellular,
  required bool onlyWhileCharging,
  bool? includeVideos,
}) => _changeSetup(
  durable,
  scope,
  (setup) => (
    albums: setup.albums,
    sharedAlbums: setup.sharedAlbums,
    policy: BackupPolicy(
      cellular: cellular,
      pauseOnBatterySaver: setup.policy.pauseOnBatterySaver,
      onlyWhileCharging: onlyWhileCharging,
      includeVideos: includeVideos ?? setup.policy.includeVideos,
    ),
    off: setup.off,
    resumeAutomatic: setup.resumeAutomatic,
  ),
);

/// Saves whether backup is turned [off], as [writeAlbumChoice] saves the albums.
Future<BackupSetup> writeBackupOff(
  Directory durable,
  AccountScope scope, {
  required bool off,
  bool resumeAutomatic = false,
}) => _changeSetup(
  durable,
  scope,
  (setup) => (
    albums: setup.albums,
    sharedAlbums: setup.sharedAlbums,
    policy: setup.policy,
    off: off,
    resumeAutomatic: off && resumeAutomatic,
  ),
);

typedef _Choices = ({
  Set<String>? albums,
  Set<String>? sharedAlbums,
  BackupPolicy policy,
  bool off,
  bool resumeAutomatic,
});

Future<BackupSetup> _changeSetup(
  Directory durable,
  AccountScope scope,
  _Choices Function(BackupSetup setup) change, [
  String Function()? temporaryToken,
]) async {
  final setup = await readBackupSetup(durable, scope);
  if (setup == null) throw const BackupSetupChanged();
  final changed = change(setup);
  await _replaceSetupFile(
    '${durable.path}/$backupSetupFileName',
    _setupRecord(
      scope,
      setup.state,
      id: setup.deviceId,
      name: setup.deviceName,
      household: setup.household,
      policy: changed.policy,
      since: setup.since,
      confirmedAt: setup.confirmedAt,
      continueFolder: setup.continueFolder,
      confirmedAccess: setup.confirmedAccess,
      albums: changed.albums,
      sharedAlbums: changed.sharedAlbums,
      off: changed.off,
      resumeAutomatic: changed.resumeAutomatic,
    ),
    (temporaryToken ?? _randomToken)(),
    () {},
  );
  return (await readBackupSetup(durable, scope))!;
}

/// Finishes the pending Continue [expected] (mobile-apps 17.2): the record in [durable] is read
/// again and must be [expected] in every field, then is replaced in one step by the same record
/// with its state `complete`. The version, the folder, the policy, the start day and the
/// confirmation time stay exactly as they were. The caller holds the account's backup lock and
/// has everything else checked; [requireActive] is asked right before the replacement, and a
/// throw leaves the pending record as it was. That last ask and the atomic rename are the
/// commit boundary: once the rename has begun nothing, a cancel included, undoes it, and there
/// is no rollback.
///
/// Throws [BackupSetupChanged] when the record is another one (or gone), [BackupSetupUnreadable]
/// when it cannot be read, and whatever [requireActive] throws.
Future<void> finishContinueSetup(
  Directory durable,
  AccountScope scope,
  BackupSetup expected, {
  required void Function() requireActive,
  String Function()? temporaryToken,
}) async {
  final folder = expected.continueFolder;
  if (expected.state != BackupSetupState.pending || folder == null) {
    throw const BackupSetupChanged();
  }
  final onDisk = await readBackupSetup(durable, scope);
  if (onDisk == null || !onDisk.matches(expected)) {
    throw const BackupSetupChanged();
  }
  final record = _setupRecord(
    scope,
    BackupSetupState.complete,
    id: expected.deviceId,
    name: expected.deviceName,
    household: expected.household,
    policy: expected.policy,
    since: expected.since,
    confirmedAt: expected.confirmedAt,
    continueFolder: folder,
    confirmedAccess: expected.confirmedAccess,
    albums: expected.albums,
    sharedAlbums: expected.sharedAlbums,
    off: expected.off,
    resumeAutomatic: expected.resumeAutomatic,
  );
  await _replaceSetupFile(
    '${durable.path}/$backupSetupFileName',
    record,
    (temporaryToken ?? _randomToken)(),
    requireActive,
  );
}

const _setupTemporarySuffix = '.tmp';

/// The token of a temporary file's name: 16 lowercase hexadecimal digits.
final _temporaryToken = RegExp(r'^[0-9a-f]{16}$');

/// A temporary file of the setup record, as this code names them.
final _setupTemporaryName = RegExp(
  '^${RegExp.escape(backupSetupFileName)}\\.[0-9a-f]{16}${RegExp.escape(_setupTemporarySuffix)}\$',
);

String _randomToken() {
  final random = Random.secure();
  return [
    for (var i = 0; i < 8; i++)
      random.nextInt(256).toRadixString(16).padLeft(2, '0'),
  ].join();
}

String _randomDeviceId() {
  final random = Random.secure();
  final bytes = List<int>.generate(16, (_) => random.nextInt(256));
  bytes[6] = bytes[6] & 0x0f | 0x40;
  bytes[8] = bytes[8] & 0x3f | 0x80;
  final hex = [for (final b in bytes) b.toRadixString(16).padLeft(2, '0')]
      .join();
  return '${hex.substring(0, 8)}-${hex.substring(8, 12)}-${hex.substring(12, 16)}-'
      '${hex.substring(16, 20)}-${hex.substring(20)}';
}
