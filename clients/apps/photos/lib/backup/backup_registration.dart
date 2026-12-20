import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

import 'backup_enrollment.dart';
import 'backup_ledger.dart';
import 'backup_policy.dart';
import 'backup_run.dart';
import 'device_folder_name.dart';
import 'files_target.dart';
import 'foreground_backup.dart' show backupLockFile;
import 'ledger_file.dart';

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
  });

  /// The account the device is set up for.
  final AccountScope scope;

  /// The folder name: the backup goes to `Photos/<deviceName>`.
  final String deviceName;

  /// The network, power and video policy.
  final BackupPolicy policy;

  /// Back up from this day on, or `null` for all time.
  final DateTime? since;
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
}

/// A registration that did not finish. What it did before stopping is safe to resume: asking
/// again with the same request continues the same device.
final class BackupRegistrationFailure implements Exception {
  /// Stopped for [problem]; [reason] is a fixed Files code for [BackupRegistrationProblem.folderBlocked]
  /// and [BackupRegistrationProblem.folderNameTaken].
  const BackupRegistrationFailure(this.problem, {this.reason});

  /// Why.
  final BackupRegistrationProblem problem;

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
  });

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
}

/// The setup record exists and is not one of this account on this build.
final class BackupSetupUnreadable implements Exception {
  /// Not readable as a setup record.
  const BackupSetupUnreadable();

  @override
  String toString() => 'BackupSetupUnreadable';
}

const _setupVersion = 1;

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

  if (field<int>('version') != _setupVersion) {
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
  return BackupSetup(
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
  Future<BackupRegistered> register(BackupRegistrationRequest request) async {
    void requireActive() {
      if (!isCurrent()) {
        throw const BackupRegistrationFailure(
          BackupRegistrationProblem.sessionEnded,
        );
      }
    }

    requireActive();
    final record = session.record;
    if (request.scope != backupScopeFor(record.server, record.accountId)) {
      throw const BackupRegistrationFailure(
        BackupRegistrationProblem.otherAccount,
      );
    }
    final name = _folderNameOf(request.deviceName);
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
    try {
      return await _register(
        request: request,
        name: name,
        household: household,
        durable: durable,
        requireActive: requireActive,
      );
    } finally {
      await lock.finish();
    }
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
        request: request,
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
        request: request,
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
    required BackupRegistrationRequest request,
    required void Function() requireActive,
  }) async {
    final path = '${durable.path}/$backupSetupFileName';
    final type = await FileSystemEntity.type(path, followLinks: false);
    if (type != FileSystemEntityType.notFound &&
        type != FileSystemEntityType.file) {
      throw const BackupRegistrationFailure(
        BackupRegistrationProblem.setupUnreadable,
      );
    }
    final record = <String, Object?>{
      'version': _setupVersion,
      'state': state.name,
      'server': scope.server,
      'account': scope.account,
      'deviceId': id,
      'deviceName': name,
      'household': household,
      'policy': {
        'cellular': request.policy.cellular.name,
        'pauseOnBatterySaver': request.policy.pauseOnBatterySaver,
        'onlyWhileCharging': request.policy.onlyWhileCharging,
        'includeVideos': request.policy.includeVideos,
      },
      'since': request.since?.toUtc().millisecondsSinceEpoch,
      'confirmedAt': clock().toUtc().millisecondsSinceEpoch,
    };
    // A file of its own name, made only if nothing is there (never through a link), so a
    // leftover or planted name is never written through; it replaces the record in one step
    // and is removed on every other way out.
    final token = temporaryToken();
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
        // The registration's own outcome is the one to report.
      }
      rethrow;
    }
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
