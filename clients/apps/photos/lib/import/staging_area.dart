import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:flutter/foundation.dart' show visibleForTesting;

import '../backup/account_scope.dart';
import 'album_guard.dart' show albumWriterRoles;
import 'import_queue.dart' show AudienceAck;

/// Where a batch's staging directory is in its life (design D12).
enum StagingPhase {
  /// The copy is in progress and a lease is held.
  staging,

  /// The copy is done and the person has not confirmed yet.
  unconfirmed,

  /// The person confirmed; the batch waits to be adopted by the app.
  confirmed,

  /// The app has a batch row for it.
  adopted,
}

/// Why one item of a share was not staged.
enum StagingRefusal {
  /// Copying it would leave less than the free-space floor.
  noSpace,

  /// Staging it would pass the staging byte cap.
  cap,

  /// The platform could not read it: the grant is denied or gone, the content
  /// is missing, or reading failed. Nothing of it was kept.
  unreadable,
}

/// A staging operation refused; `toString` is a fixed code and no exception
/// names an account, server, batch or file.
abstract class StagingException implements Exception {
  /// Subtypes carry nothing a caller must not log.
  const StagingException();
}

/// The batch id is taken in this account; staging never reuses a directory.
final class StagingBatchExists extends StagingException {
  /// A batch with that id already exists (in any phase).
  const StagingBatchExists();

  @override
  String toString() => 'StagingBatchExists';
}

/// Why the person's choices cannot be kept.
enum ChoiceFault {
  /// Malformed: an album id that is not a global id, a role that is not
  /// `owner` or `editor`, an acknowledgement that does not fit its album, role
  /// or time.
  invalid,

  /// Made as another account, for another batch, household or epoch than the
  /// batch they are offered to (or not saying which).
  stale,
}

/// The choices offered to [StagingBatch.confirm] cannot be kept; nothing was
/// written.
final class StagingChoiceRefused extends StagingException {
  /// Refused for [fault].
  const StagingChoiceRefused(this.fault);

  /// Why.
  final ChoiceFault fault;

  @override
  String toString() => 'StagingChoiceRefused';
}

/// A manifest does not describe the directory it sits in.
final class StagingManifestInvalid extends StagingException {
  /// The manifest is unreadable, names another batch or owner, or lists unsafe
  /// or duplicate item ids. The directory is reported and kept, never deleted.
  const StagingManifestInvalid();

  @override
  String toString() => 'StagingManifestInvalid';
}

/// The account's staging directory is a link or otherwise not ours.
final class StagingUnsafePath extends StagingException {
  /// A link stands where the account's directory should be.
  const StagingUnsafePath();

  @override
  String toString() => 'StagingUnsafePath';
}

/// The caller's `mayCreate` check said no: staging stopped before it created the
/// next file and removed what this call had created.
final class StagingFenced extends StagingException {
  /// The refusal carries no detail: a code is all a caller needs.
  const StagingFenced();

  @override
  String toString() => 'StagingFenced';
}

/// The share ended (cancelled or finished) while the platform was copying it:
/// staging stopped and removed what this call had created.
final class StagingCancelled extends StagingException {
  /// The refusal carries no detail but whether what it had created could be removed.
  const StagingCancelled({this.copiesStay = false});

  /// The copies this call had made could not be deleted: they stay, charged to the budget, until
  /// the next cleanup.
  final bool copiesStay;

  @override
  String toString() => 'StagingCancelled';
}

/// The platform could not write or make durable what it read, could not remove
/// a partial file, or answered with something that is not on the disk. The
/// batch is lost: [StagingArea.stageCopied] deletes it.
final class PlatformCopyFailed extends StagingException {
  /// A failure with a fixed [code] (`write_failed`, `cleanup_failed`, ...).
  /// [retainedBytes] is what the platform says is still on the disk when it
  /// could not remove a partial file (`cleanup_failed`); the staging area does
  /// not rely on it, it deletes the batch directory itself and gives bytes back
  /// only once that worked.
  const PlatformCopyFailed(this.code, {this.retainedBytes = 0});

  /// The fixed code.
  final String code;

  /// Bytes the platform could not remove, or 0.
  final int retainedBytes;

  @override
  String toString() => 'PlatformCopyFailed($code)';
}

const int _gib = 1024 * 1024 * 1024;

/// The tunable bounds of staging (design D12).
final class StagingBounds {
  /// The initial bounds: 100 items per share, about 5 GiB staged, a 1 GiB floor.
  const StagingBounds({
    this.maxItems = 100,
    this.maxBytes = 5 * _gib,
    this.freeSpaceFloor = _gib,
    this.ttl = const Duration(hours: 24),
  });

  /// Items taken from one share; the rest are reported, not staged.
  final int maxItems;

  /// Bytes staged for one account in total, waiting items included.
  final int maxBytes;

  /// Free bytes that must remain after staging an item.
  final int freeSpaceFloor;

  /// How long a lease or temporary file may be stale before it expires.
  final Duration ttl;
}

/// One file the OS handed over, to be copied into staging.
final class IncomingItem {
  /// An item with [id] (a file-name-safe id, also the staged file's name) whose
  /// bytes [open] streams. A negative [size] means the sender did not say; a
  /// declared size is a hint that never replaces counting the real bytes.
  const IncomingItem({
    required this.id,
    required this.displayName,
    required this.mediaType,
    required this.part,
    required this.size,
    required this.open,
    this.groupId,
  });

  /// The item's id.
  final String id;

  /// The name shown to the person.
  final String displayName;

  /// The media type.
  final String mediaType;

  /// `single`, `still` or `motion`.
  final String part;

  /// Ties the parts of one Live Photo together.
  final String? groupId;

  /// Declared byte length, negative when unknown.
  final int size;

  /// Streams the bytes.
  final Stream<List<int>> Function() open;
}

/// One item the platform copies itself (Android: Kotlin streams the shared URI
/// into the batch directory); Dart owns its id, the batch, the manifest and the
/// accounting, the platform only writes bytes.
final class PlatformItem {
  /// An item with [id] (a file-name-safe id, also the staged file's name).
  /// A negative [size] means the sender did not say.
  const PlatformItem({
    required this.id,
    required this.displayName,
    required this.mediaType,
    required this.part,
    required this.size,
    this.groupId,
  });

  /// The item's id.
  final String id;

  /// The name shown to the person.
  final String displayName;

  /// The media type.
  final String mediaType;

  /// `single`, `still` or `motion`.
  final String part;

  /// Ties the parts of one Live Photo together.
  final String? groupId;

  /// Declared byte length, negative when unknown; a hint only.
  final int size;
}

/// What [StagingArea.stageCopied] gives the platform for one item.
final class PlatformCall {
  /// A call for [item] into [directory], with the room left in each ledger.
  const PlatformCall({
    required this.item,
    required this.directory,
    required this.capRoom,
    required this.spaceRoom,
    required this.touchLease,
  });

  /// The item to copy to `<directory>/<item.id>`.
  final PlatformItem item;

  /// The batch's directory.
  final Directory directory;

  /// What the byte cap still allows (all of it is reserved for this call).
  final int capRoom;

  /// What the free space still allows above the floor.
  final int spaceRoom;

  /// Keeps the batch's lease alive during a long copy.
  final Future<void> Function() touchLease;
}

/// What the platform answered for one item; any other failure is thrown.
sealed class PlatformCopy {
  const PlatformCopy();
}

/// The file is at `<directory>/<id>`, [size] bytes.
final class PlatformCopied extends PlatformCopy {
  /// A finished copy of [size] bytes.
  const PlatformCopied(this.size);

  /// The bytes the platform says it wrote; checked against the file.
  final int size;
}

/// The item was not copied and nothing of it is left: it is refused alone.
final class PlatformSkipped extends PlatformCopy {
  /// Skipped for [refusal].
  const PlatformSkipped(this.refusal);

  /// Why.
  final StagingRefusal refusal;
}

/// The share ended while the item was copied; nothing of it is left.
final class PlatformCancelled extends PlatformCopy {
  /// The share ended.
  const PlatformCancelled();
}

/// A staged file as the manifest records it.
final class StagedItem {
  /// A staged copy of an item.
  const StagedItem({
    required this.id,
    required this.part,
    required this.displayName,
    required this.mediaType,
    required this.size,
    this.groupId,
  });

  factory StagedItem._fromJson(Map<String, Object?> json) => StagedItem(
    id: json['id']! as String,
    part: json['part']! as String,
    groupId: json['group_id'] as String?,
    displayName: json['display_name']! as String,
    mediaType: json['media_type']! as String,
    size: json['size']! as int,
  );

  /// The item id; the staged file has this name.
  final String id;

  /// `single`, `still` or `motion`.
  final String part;

  /// Ties the parts of one Live Photo together.
  final String? groupId;

  /// The name shown to the person.
  final String displayName;

  /// The media type.
  final String mediaType;

  /// Byte length of the staged copy.
  final int size;

  Map<String, Object?> _toJson() => {
    'id': id,
    'part': part,
    'group_id': groupId,
    'display_name': displayName,
    'media_type': mediaType,
    'size': size,
  };
}

/// What the person chose when they confirmed a share (design D7, D11): the
/// destination, the audience acknowledgement and the mobile-data opt-in of this
/// batch alone. Only ids, enums, flags and timestamps: never an album title or
/// a credential.
final class ConfirmedChoices {
  /// Choices made for [householdId] under staging [epoch]; [albumId] null is a
  /// private batch.
  const ConfirmedChoices({
    this.scope,
    this.batchId,
    this.householdId,
    this.epoch,
    this.albumId,
    this.albumRole,
    this.ack,
    this.cellular = false,
  });

  /// The account (server and account id) the person chose as (checked at
  /// confirmation, not stored).
  final AccountScope? scope;

  /// The batch the person chose for (checked at confirmation, not stored).
  final String? batchId;

  /// The household the person chose for (checked at confirmation, not stored).
  final String? householdId;

  /// The staging epoch the person chose under (checked, not stored).
  final int? epoch;

  /// The global id of the album (`stube:photos:album:<uuid>`), or null.
  final String? albumId;

  /// The role the album list showed for it: `owner` or `editor`.
  final String? albumRole;

  /// The audience acknowledgement the person gave, if any.
  final AudienceAck? ack;

  /// Whether this batch may use mobile data.
  final bool cellular;

  static final RegExp _albumShape = RegExp(
    r'^stube:photos:album:'
    r'[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$',
  );

  /// Whether the choices are well formed, for one validator on every path (the
  /// confirmation and what is read back from the manifest): a global album id,
  /// a role of exactly `owner` or `editor`, and an acknowledgement for that
  /// album and role dated no later than [now] (with the usual skew) and no
  /// earlier than the batch's [createdAt]. Nothing is defaulted in.
  ChoiceFault? semanticFault({
    required DateTime now,
    required DateTime createdAt,
  }) {
    final album = albumId, role = albumRole, given = ack;
    if (album == null) {
      return role != null || given != null ? ChoiceFault.invalid : null;
    }
    if (!_albumShape.hasMatch(album) || !albumWriterRoles.contains(role)) {
      return ChoiceFault.invalid;
    }
    if (given != null &&
        (given.albumId != album ||
            given.role != role ||
            !given.plausible(now, createdAt))) {
      return ChoiceFault.invalid;
    }
    return null;
  }

  /// Why these choices cannot be kept for [batchId] of [scope] and
  /// [householdId] under [epoch], or null: they must have been made as that
  /// account, for that batch, household and epoch (a choice that names none of
  /// them fails closed), and be well formed.
  ChoiceFault? faultFor({
    required AccountScope scope,
    required String batchId,
    required String householdId,
    required int epoch,
    required DateTime now,
    required DateTime createdAt,
  }) {
    if (this.scope != scope ||
        this.batchId != batchId ||
        this.householdId != householdId ||
        this.epoch != epoch) {
      return ChoiceFault.stale;
    }
    return semanticFault(now: now, createdAt: createdAt);
  }

  /// The stored form: nothing of [scope], [batchId], [householdId], [epoch].
  Map<String, Object?> _toJson() => {
    'album': albumId,
    'role': albumRole,
    'ack': ack == null ? null : jsonDecode(ack!.encode()),
    'cellular': cellular,
  };

  // Strict: whatever is not exactly what was written refuses the manifest.
  factory ConfirmedChoices._fromJson(Map<String, Object?> json) {
    final album = json['album'],
        role = json['role'],
        cellular = json['cellular'];
    final stored = json['ack'];
    if ((album != null && album is! String) ||
        (role != null && role is! String) ||
        cellular is! bool) {
      throw const FormatException();
    }
    final ack = stored == null ? null : AudienceAck.parse(jsonEncode(stored));
    if (stored != null && ack == null) throw const FormatException();
    if (album == null && (role != null || ack != null)) {
      throw const FormatException();
    }
    if (album != null && role == null) throw const FormatException();
    if (ack != null && (ack.albumId != album || ack.role != role)) {
      throw const FormatException();
    }
    return ConfirmedChoices(
      albumId: album as String?,
      albumRole: role as String?,
      ack: ack,
      cellular: cellular,
    );
  }
}

/// `manifest.json` of a batch: its owner and phase, who confirmed it for which
/// household, and what was staged.
final class StagingManifest {
  /// A manifest at [phase].
  const StagingManifest({
    required this.batchId,
    required this.owner,
    required this.phase,
    required this.createdAt,
    this.confirmedAt,
    this.householdId,
    this.choices,
    this.items = const [],
  });

  factory StagingManifest._fromJson(Map<String, Object?> json) {
    final createdAt = _fromMs(json['created_at']! as int);
    final confirmedAt = json['confirmed_at'] == null
        ? null
        : _fromMs(json['confirmed_at']! as int);
    final stored = json['choices'];
    final choices = stored == null
        ? null
        : ConfirmedChoices._fromJson(stored as Map<String, Object?>);
    // What was kept must still pass the confirmation's own checks, against the
    // time it was confirmed at: a hand-edited manifest never reaches the queue.
    if (choices != null &&
        (confirmedAt == null ||
            choices.semanticFault(now: confirmedAt, createdAt: createdAt) !=
                null)) {
      throw const FormatException();
    }
    return StagingManifest(
      batchId: json['batch_id']! as String,
      owner: json['owner']! as String,
      phase: StagingPhase.values.byName(json['phase']! as String),
      createdAt: createdAt,
      confirmedAt: confirmedAt,
      householdId: json['household_id'] as String?,
      choices: choices,
      items: [
        for (final i in json['items']! as List<Object?>)
          StagedItem._fromJson(i! as Map<String, Object?>),
      ],
    );
  }

  /// The batch's id; it must equal its directory's name.
  final String batchId;

  /// The owner marker: the account directory under the root,
  /// `<server-key>/<account-key>[-e<epoch>]`. A manifest copied into another
  /// generation's directory does not match it and is refused.
  final String owner;

  /// The batch's phase.
  final StagingPhase phase;

  /// When staging began.
  final DateTime createdAt;

  /// When the person confirmed, once they did.
  final DateTime? confirmedAt;

  /// The household the batch was confirmed for.
  final String? householdId;

  /// What the person chose when they confirmed; null for a batch confirmed
  /// before choices were kept (private, Wi-Fi only).
  final ConfirmedChoices? choices;

  /// What was staged.
  final List<StagedItem> items;

  StagingManifest _with({
    StagingPhase? phase,
    DateTime? confirmedAt,
    String? householdId,
    ConfirmedChoices? choices,
    List<StagedItem>? items,
  }) => StagingManifest(
    batchId: batchId,
    owner: owner,
    phase: phase ?? this.phase,
    createdAt: createdAt,
    confirmedAt: confirmedAt ?? this.confirmedAt,
    householdId: householdId ?? this.householdId,
    choices: choices ?? this.choices,
    items: items ?? this.items,
  );

  Map<String, Object?> _toJson() => {
    'v': 1,
    'batch_id': batchId,
    'owner': owner,
    'phase': phase.name,
    'created_at': createdAt.millisecondsSinceEpoch,
    'confirmed_at': confirmedAt?.millisecondsSinceEpoch,
    'household_id': householdId,
    if (choices != null) 'choices': choices!._toJson(),
    'items': [for (final i in items) i._toJson()],
  };
}

DateTime _fromMs(int ms) =>
    DateTime.fromMillisecondsSinceEpoch(ms, isUtc: true);

/// What [StagingArea.stageShare] answers.
sealed class StagingResult {
  const StagingResult();
}

/// The share was staged as an unconfirmed batch.
final class ShareStaged extends StagingResult {
  /// What was staged, what was refused item by item, and how many were left out.
  const ShareStaged({
    required this.batchId,
    required this.staged,
    required this.refused,
    required this.leftOut,
    this.createdAt,
  });

  /// When the instance this call created was created, so a caller can tell it
  /// from a later batch with the same id.
  final DateTime? createdAt;

  /// The batch holding the staged files.
  final String batchId;

  /// The items that were staged, at the size actually written.
  final List<StagedItem> staged;

  /// The ids of items refused, with the reason.
  final Map<String, StagingRefusal> refused;

  /// Items past the per-share cap, not staged.
  final int leftOut;
}

/// The staging cap is reached; nothing was staged or deleted.
final class ShareRefused extends StagingResult {
  /// Refused while [waiting] items (named for the person) hold the cap.
  const ShareRefused({required this.waiting});

  /// Display names of the waiting items, as the caller supplied them.
  final List<String> waiting;
}

/// One batch's staging directory: `manifest.json`, `lease` and the files.
final class StagingBatch {
  StagingBatch._(this._area, this.directory, this._manifest);

  final StagingArea _area;

  /// The batch's directory.
  final Directory directory;
  StagingManifest _manifest;

  /// The current manifest.
  StagingManifest get manifest => _manifest;

  File get _lease => File('${directory.path}/lease');

  /// Rewrites the lease heartbeat; the app and the extension call it at least
  /// once a minute while they copy or upload.
  Future<void> touchLease() async {
    await _area.atStep('lease');
    await _writeAtomic(
      _lease,
      _area.now().toUtc().millisecondsSinceEpoch.toString(),
    );
    await _area.atStep('leased');
  }

  /// When the lease was last refreshed. A directory with no readable lease
  /// counts from its manifest's creation time (for one with no manifest either,
  /// the directory's own modification time).
  DateTime get leaseTime {
    try {
      return _fromMs(int.parse(_lease.readAsStringSync()));
    } on Object {
      return _manifest.createdAt;
    }
  }

  /// Records the person's confirmation for [householdId] (an atomic rename)
  /// and drops the lease: a confirmed batch is protected by its phase.
  Future<void> confirm({
    required String householdId,
    ConfirmedChoices? choices,
  }) async {
    if (_manifest.phase != StagingPhase.unconfirmed) {
      throw StateError('only an unconfirmed batch can be confirmed');
    }
    final now = _area.now().toUtc();
    // Checked here, so no caller can keep a choice the gate would refuse.
    final fault = choices?.faultFor(
      scope: _area.scope,
      batchId: _manifest.batchId,
      householdId: householdId,
      epoch: _area.epoch,
      now: now,
      createdAt: _manifest.createdAt,
    );
    if (fault != null) throw StagingChoiceRefused(fault);
    await _setManifest(
      _manifest._with(
        phase: StagingPhase.confirmed,
        confirmedAt: now,
        householdId: householdId,
        choices: choices,
      ),
    );
    // Decided: the phase protects the batch now, and it is no sheet of this isolate any more.
    _area._forgetMade(_manifest.batchId);
    if (_lease.existsSync()) await _lease.delete();
  }

  /// Marks a confirmed batch as adopted by the app.
  Future<void> markAdopted() async {
    if (_manifest.phase == StagingPhase.adopted) return;
    if (_manifest.phase != StagingPhase.confirmed) {
      throw StateError('only a confirmed batch can be adopted');
    }
    await _setManifest(_manifest._with(phase: StagingPhase.adopted));
  }

  Future<void> _setManifest(StagingManifest manifest) async {
    await _writeAtomic(
      File('${directory.path}/manifest.json'),
      jsonEncode(manifest._toJson()),
    );
    _manifest = manifest;
  }
}

Future<void> _writeAtomic(File file, String content) async {
  final temp = File('${file.path}.tmp');
  await temp.writeAsString(content, flush: true);
  await temp.rename(file.path);
}

/// Copies one item into its batch under the two ledgers; [_Held] is what the
/// copy has reserved and not yet settled.
typedef _CopyOne = Future<({int size, StagingRefusal? refusal})> Function(
  StagingBatch batch,
  IncomingItem item,
  _Budget budget,
  _Volume volume,
  _Held held,
);

/// The bytes one copy in flight has reserved in both ledgers and not given back
/// or handed on to the finished items.
final class _Held {
  int bytes = 0;
}

/// An account's running byte count, shared by every [StagingArea] of the
/// account in this isolate so two shares staging at once cannot both spend the
/// same room. It is re-read from disk whenever no copy is in flight.
final class _Budget {
  static final Map<String, _Budget> _all = {};
  static _Budget of(String key) => _all.putIfAbsent(key, _Budget.new);

  int used = 0;
  int inflight = 0;
  Future<void> _tail = Future.value();

  Future<T> locked<T>(Future<T> Function() body) {
    final done = Completer<T>();
    final previous = _tail;
    _tail = done.future.then((_) {}, onError: (_) {});
    previous.then((_) async {
      try {
        done.complete(await body());
      } on Object catch (error, stack) {
        done.completeError(error, stack);
      }
    });
    return done.future;
  }
}

/// The free space of one staging root, shared by every [StagingArea] under it
/// in this isolate. The ledger is a static of this isolate: another isolate, or
/// another process, has its own and sees this one's writes only through the
/// next idle reading of the disk.
///
/// The free space is read once, when no copy is in flight, and every chunk
/// written since is subtracted from that reading: [spent] is what the copies
/// running now (and the ones that finished while they ran) have taken. A copy
/// that is refused or fails gives its bytes back. The reading is never retaken
/// while a copy runs, so no byte is subtracted twice and no two copies can each
/// spend the whole room. Other processes' writes are not seen until the next
/// idle reading.
final class _Volume {
  static final Map<String, _Volume> _all = {};
  static _Volume of(String key) => _all.putIfAbsent(key, _Volume.new);

  int free = 0;
  int spent = 0;
  int inflight = 0;
  Future<void> _tail = Future.value();

  Future<T> _locked<T>(Future<T> Function() body) {
    final done = Completer<T>();
    final previous = _tail;
    _tail = done.future.then((_) {}, onError: (_) {});
    previous.then((_) async {
      try {
        done.complete(await body());
      } on Object catch (error, stack) {
        done.completeError(error, stack);
      }
    });
    return done.future;
  }

  /// Starts a copy: takes a fresh reading when nothing else is copying.
  Future<void> begin(Future<int> Function() reading) => _locked(() async {
    if (inflight == 0) {
      free = await reading();
      spent = 0;
    }
    inflight++;
  });

  void end() => inflight--;
}

/// An account's staging area (design D12): a directory per batch under
/// `<root>/<server-key>/<account-key>/`, bounded, leased and swept.
///
/// The directory belongs to one epoch of the account (the queue's epoch, which
/// advances when a sign-out ends): epoch 0 is `<account-key>`, a later one
/// `<account-key>-e<epoch>`. An area deletes only its own epoch's directory and
/// those of older epochs, never a newer one, so a sign-out that is still
/// deleting after the account signed in again (it was paused, or took over by
/// mistake) cannot reach the new session's files, whatever it is slow to do.
///
/// Every operation stays inside the account's own directory and never follows a
/// link. Platform copying (Kotlin, the iOS extension) writes the same layout;
/// wiring the root and the free-space reading is the app's job.
final class StagingArea {
  /// The staging area of [scope] under [root].
  StagingArea({
    required Directory root,
    required this.scope,
    required this._freeSpace,
    this.bounds = const StagingBounds(),
    this.epoch = 0,
    DateTime Function()? now,
  }) : now = now ?? DateTime.now,
       _volumeKey = root.path,
       _owner =
           '${_key(scope.server)}/${_key(scope.account)}'
           '${epoch == 0 ? '' : '-e$epoch'}',
       _server = Directory('${root.path}/${_key(scope.server)}'),
       accountDirectory = Directory(
         '${root.path}/${_key(scope.server)}/${_key(scope.account)}'
         '${epoch == 0 ? '' : '-e$epoch'}',
       );

  /// The epoch of the account this area stages for ([ImportQueue.epoch] of the
  /// handle it is used with). The platform side writes into [accountDirectory].
  final int epoch;
  final Directory _server;

  /// Runs before a deletion step ('list' before the account's directories are
  /// read, 'delete' before each entry or batch is removed) and around a lease
  /// write ('lease' before it, 'leased' after it); tests pause here.
  @visibleForTesting
  Future<void> Function(String step)? onStep;

  /// Where the operations of this library (and its extensions) pause for
  /// [onStep].
  Future<void> atStep(String step) async => onStep?.call(step);

  /// The server and account this area belongs to.
  final AccountScope scope;

  /// The bounds in force.
  final StagingBounds bounds;

  /// The clock; tests move it.
  final DateTime Function() now;

  /// `<root>/<server-key>/<account-key>[-e<epoch>]`: where this area stages,
  /// and (with the directories of older epochs) the only place it deletes.
  final Directory accountDirectory;
  final Future<int> Function() _freeSpace;
  final String _owner;
  final String _volumeKey;

  static String _key(String value) =>
      sha256.convert(utf8.encode(value)).toString().substring(0, 32);

  /// The directory name a server or an account has under the staging root and in the share inbox:
  /// the first 32 hex characters of the SHA-256 of its text.
  static String keyOf(String value) => _key(value);

  /// The owner marker a batch of this area's account and epoch carries in its manifest.
  String get ownerMarker => _owner;

  static final RegExp _safe = RegExp(r'^[A-Za-z0-9_-]{1,64}$');
  static const Set<String> _reserved = {'lease', 'manifest.json'};

  static void _checkId(String id) {
    if (!_safe.hasMatch(id) || _reserved.contains(id.toLowerCase())) {
      throw ArgumentError('not a safe staging id');
    }
  }

  // Ids that differ only by case would share a file on a case-insensitive
  // volume.
  static bool _unique(Iterable<String> ids) {
    final seen = <String>{};
    return ids.every((id) => seen.add(id.toLowerCase()));
  }

  String _path(String batchId) => '${accountDirectory.path}/$batchId';

  // One decision at a time per batch, across every area and gate on the account's directory:
  // confirm, discard, adopt and the sweep take turns.
  static final Map<String, Future<void>> _tails = {};

  /// Runs [body] alone on batch [batchId]: another call for the same batch of the same account
  /// directory (in this isolate) starts when it is done. Confirm, discard, adoption and the sweep
  /// all go through it, so of two that meet exactly one acts first and the other reads what that
  /// left.
  Future<T> exclusive<T>(String batchId, Future<T> Function() body) async {
    final key = _path(batchId);
    final before = _tails[key] ?? Future<void>.value();
    final done = Completer<void>();
    final mine = before.then((_) => done.future);
    _tails[key] = mine;
    await before;
    try {
      return await body();
    } finally {
      done.complete();
      if (identical(_tails[key], mine)) unawaited(_tails.remove(key));
    }
  }

  // The batches this isolate made and has not deleted: it is copying them or holds their sheet.
  // A dead copy of an earlier engine is in no such list, whatever its lease says.
  static final Map<String, Set<String>> _madeHere = {};

  /// Whether this isolate made batch [batchId] and has not deleted it: a copy of its own, or a
  /// sheet it shows. The sweep of the owner of the account never takes such a batch.
  bool madeHere(String batchId) =>
      _madeHere[accountDirectory.path]?.contains(batchId) ?? false;

  /// Forgets every batch this isolate made, as if they had been left by another engine.
  @visibleForTesting
  static void forgetBatchesMadeHere() => _madeHere.clear();

  // The batch is decided or gone: it is no copy and no sheet of this isolate, whether or not its
  // directory could be deleted. A directory that stays is a leftover for the next sweep.
  void _forgetMade(String batchId) =>
      _madeHere[accountDirectory.path]?.remove(batchId);

  /// Whether the server and account directories under the root are what they
  /// should be: real directories, or not there yet.
  ///
  /// The root itself is trusted (the app chose it); only what lies below it is
  /// checked, because a link or a file in either place would redirect every
  /// create, read, size count and delete to somewhere else. The check is made
  /// when an operation starts: a link planted between the check and the
  /// operation by something with write access to the root is not defended
  /// against.
  bool get directoriesAreSafe {
    for (final directory in [accountDirectory.parent, accountDirectory]) {
      final type = FileSystemEntity.typeSync(
        directory.path,
        followLinks: false,
      );
      if (type == FileSystemEntityType.notFound) return true;
      if (type != FileSystemEntityType.directory) return false;
    }
    return true;
  }

  void _requireSafeDirectories() {
    if (!directoriesAreSafe) throw const StagingUnsafePath();
  }

  /// Claims the new batch [batchId]: its directory and lease, atomically.
  ///
  /// A batch id is never reused: any entry already carrying that name (a
  /// directory of any phase, a file, a link) throws [StagingBatchExists] and
  /// nothing of it is touched.
  Future<StagingBatch> beginBatch(String batchId) async {
    _checkId(batchId);
    _requireSafeDirectories();
    final path = _path(batchId);
    if (FileSystemEntity.typeSync(path, followLinks: false) !=
        FileSystemEntityType.notFound) {
      throw const StagingBatchExists();
    }
    await Directory(path).create(recursive: true);
    try {
      // Exclusive creation is the claim: of two callers that got this far,
      // one wins, and the loser removes nothing.
      await File('$path/lease').create(exclusive: true);
    } on FileSystemException {
      throw const StagingBatchExists();
    }
    final batch = StagingBatch._(
      this,
      Directory(path),
      StagingManifest(
        batchId: batchId,
        owner: _owner,
        phase: StagingPhase.staging,
        createdAt: now().toUtc(),
      ),
    );
    (_madeHere[accountDirectory.path] ??= {}).add(batchId);
    try {
      await batch.touchLease();
      await batch._setManifest(batch.manifest);
    } on Object {
      _forgetMade(batchId);
      rethrow;
    }
    return batch;
  }

  /// The batch [batchId], or null when no directory of that name exists (a link
  /// of that name does not count). A link or a file in place of the server or
  /// account directory throws [StagingUnsafePath]. A
  /// directory with no manifest (a crash after the copy) reads as `staging`; a
  /// manifest that does not describe its directory throws
  /// [StagingManifestInvalid].
  Future<StagingBatch?> batch(String batchId) async {
    _checkId(batchId);
    _requireSafeDirectories();
    final path = _path(batchId);
    if (FileSystemEntity.typeSync(path, followLinks: false) !=
        FileSystemEntityType.directory) {
      return null;
    }
    return _open(Directory(path), batchId);
  }

  StagingBatch _open(Directory directory, String batchId) {
    final file = File('${directory.path}/manifest.json');
    if (FileSystemEntity.typeSync(file.path, followLinks: false) ==
        FileSystemEntityType.notFound) {
      return StagingBatch._(
        this,
        directory,
        StagingManifest(
          batchId: batchId,
          owner: _owner,
          phase: StagingPhase.staging,
          createdAt: directory.statSync().modified.toUtc(),
        ),
      );
    }
    final StagingManifest manifest;
    try {
      if (FileSystemEntity.isLinkSync(file.path)) throw const FormatException();
      manifest = StagingManifest._fromJson(
        jsonDecode(file.readAsStringSync()) as Map<String, Object?>,
      );
      if (manifest.batchId != batchId ||
          manifest.owner != _owner ||
          !_unique([for (final i in manifest.items) i.id])) {
        throw const FormatException();
      }
      for (final i in manifest.items) {
        _checkId(i.id);
      }
    } on Object {
      throw const StagingManifestInvalid();
    }
    return StagingBatch._(this, directory, manifest);
  }

  /// Deletes the directory of batch [batchId] and everything in it; never a
  /// link, and nothing outside this account's directory.
  Future<void> deleteBatch(String batchId) async {
    _checkId(batchId);
    _requireSafeDirectories();
    final path = _path(batchId);
    try {
      if (FileSystemEntity.typeSync(path, followLinks: false) ==
          FileSystemEntityType.directory) {
        await onStep?.call('delete');
        await Directory(path).delete(recursive: true);
      }
    } finally {
      _forgetMade(batchId);
    }
  }

  /// Deletes everything staged for this account, whatever its phase and
  /// whether or not the app has a row for it: batch directories (an unadopted
  /// confirmed, parked or unconfirmed one, one with no manifest), and any other
  /// entry of the account directory, and the directories of older epochs. It
  /// touches nothing outside `<root>/<server-key>/<account-key>[-e<n>]` for an
  /// epoch up to this area's: a newer epoch's staging, other accounts and
  /// servers stay, and
  /// no link is ever followed (a link is removed as a link; what it points at is
  /// not touched). A link or a file in place of the server or account directory
  /// throws [StagingUnsafePath]. One entry that cannot be deleted does not stop
  /// the others: it is counted in `failed`, and a second call finds it again.
  Future<({int deleted, int failed})> deleteAll() async {
    _requireSafeDirectories();
    await onStep?.call('list');
    var deleted = 0, failed = 0;
    // The directories of older epochs are dead: whatever the account staged
    // before it last signed out. Never one of a newer epoch.
    final older = await _olderDirectories();
    for (final directory in older) {
      await onStep?.call('delete');
      if (await _remove(directory.path)) {
        deleted++;
      } else {
        failed++;
      }
    }
    if (FileSystemEntity.typeSync(accountDirectory.path, followLinks: false) !=
        FileSystemEntityType.directory) {
      return (deleted: deleted, failed: failed);
    }
    final entries = await accountDirectory.list(followLinks: false).toList();
    for (final entry in entries) {
      await onStep?.call('delete');
      if (await _remove(entry.path)) {
        deleted++;
      } else {
        failed++;
      }
    }
    return (deleted: deleted, failed: failed);
  }

  /// Whether anything is staged for this account in ANY epoch: a directory of the account (the
  /// epoch-0 folder or any `-e<n>`) that holds at least one entry. Only reads; it follows no
  /// link. A folder it cannot look into counts as holding something (it fails closed), and a
  /// link or a file where the server or account folder should be throws [StagingUnsafePath].
  Future<bool> hasAnyStaged() async {
    _requireSafeDirectories();
    if (FileSystemEntity.typeSync(_server.path, followLinks: false) !=
        FileSystemEntityType.directory) {
      return false;
    }
    final key = _key(scope.account);
    final name = RegExp('^${RegExp.escape(key)}(?:-e[0-9]+)?\$');
    try {
      for (final entry in await _server.list(followLinks: false).toList()) {
        final segment = entry.uri.pathSegments.where((s) => s.isNotEmpty).last;
        if (!name.hasMatch(segment)) continue;
        if (entry is! Directory) return true;
        if (await entry.list(followLinks: false).isEmpty == false) return true;
      }
    } on FileSystemException {
      return true;
    }
    return false;
  }

  // The account's directories of epochs before [epoch], as the server
  // directory holds them (`<account-key>` for epoch 0, `<account-key>-e<n>`).
  Future<List<FileSystemEntity>> _olderDirectories() async {
    if (epoch == 0 ||
        FileSystemEntity.typeSync(_server.path, followLinks: false) !=
            FileSystemEntityType.directory) {
      return const [];
    }
    final key = _key(scope.account);
    final name = RegExp('^${RegExp.escape(key)}(?:-e([0-9]+))?\$');
    return [
      for (final entry in await _server.list(followLinks: false).toList())
        if (name.firstMatch(
              entry.uri.pathSegments.where((s) => s.isNotEmpty).last,
            )
            case final m?)
          if (int.parse(m.group(1) ?? '0') < epoch) entry,
    ];
  }

  // Deletes one entry; a link is removed as a link. False when it could not be.
  Future<bool> _remove(String path) async {
    try {
      switch (FileSystemEntity.typeSync(path, followLinks: false)) {
        case FileSystemEntityType.directory:
          await Directory(path).delete(recursive: true);
        case FileSystemEntityType.link:
          await Link(path).delete();
        case FileSystemEntityType.notFound:
          break;
        default:
          await File(path).delete();
      }
      return true;
    } on Object {
      return false;
    }
  }

  /// Bytes staged for this account, temporary files and waiting items
  /// included. Links are neither followed nor counted.
  Future<int> stagedBytes() async {
    if (!directoriesAreSafe || !accountDirectory.existsSync()) return 0;
    var total = 0;
    await for (final entity in accountDirectory.list(
      recursive: true,
      followLinks: false,
    )) {
      if (entity is! File) continue;
      final name = entity.uri.pathSegments.last;
      if (name == 'manifest.json' || name == 'lease') continue;
      total += await entity.length();
    }
    return total;
  }

  /// Stages [items] as the unconfirmed batch [batchId].
  ///
  /// At most [StagingBounds.maxItems] are taken, the rest counted in
  /// [ShareStaged.leftOut]. The budget is spent on the bytes actually read, a
  /// chunk at a time and before it is written: an item that would pass the byte
  /// cap or leave less than the free-space floor is refused alone (its partial
  /// file removed) and the others go on, whatever size it declared. Two shares
  /// staging at once share one account budget. When the byte cap is already
  /// reached nothing is staged: the answer is a [ShareRefused] naming
  /// [waiting], and nothing is deleted to make room. An existing batch id
  /// throws [StagingBatchExists] and leaves that batch as it was.
  Future<StagingResult> stageShare(
    String batchId,
    List<IncomingItem> items, {
    List<String> waiting = const [],
    Future<bool> Function()? mayCreate,
  }) {
    _checkId(batchId);
    for (final item in items) {
      _checkId(item.id);
    }
    if (!_unique([for (final i in items) i.id])) {
      throw ArgumentError('duplicate staging ids');
    }
    return _stageShare(
      batchId,
      items,
      waiting,
      mayCreate,
      (batch, item, budget, volume, held) => _copy(batch, item, budget, volume),
    );
  }

  /// Stages a share the platform copies itself, the way [stageShare] stages
  /// one Dart streams: the same batch, lease, manifest, bounds, fence and
  /// refunds, but each item's bytes are written by [copy] straight to
  /// `<directory>/<id>`.
  ///
  /// The accounting is Dart's and counts real bytes. Before each call all the
  /// room the two ledgers still have is reserved (so no other copy can spend
  /// it) and handed over as [PlatformCall.capRoom] and
  /// [PlatformCall.spaceRoom]; once the file is checked on disk, only what it
  /// did not take is given back. A refused, skipped or cancelled item gives
  /// back all of it. [mayCreate] is asked before every call. A [copy] that
  /// throws, or an answer that does not match the disk, loses the batch: it is
  /// deleted, and the bytes it held are given back only once it is gone.
  /// A cancelled item throws [StagingCancelled] after the same cleanup.
  Future<StagingResult> stageCopied(
    String batchId,
    List<PlatformItem> items,
    Future<PlatformCopy> Function(PlatformCall call) copy, {
    List<String> waiting = const [],
    Future<bool> Function()? mayCreate,
  }) {
    _checkId(batchId);
    for (final item in items) {
      _checkId(item.id);
    }
    if (!_unique([for (final i in items) i.id])) {
      throw ArgumentError('duplicate staging ids');
    }
    final byId = {for (final i in items) i.id: i};
    return _stageShare(
      batchId,
      [
        for (final i in items)
          IncomingItem(
            id: i.id,
            displayName: i.displayName,
            mediaType: i.mediaType,
            part: i.part,
            groupId: i.groupId,
            size: i.size,
            open: () => const Stream.empty(),
          ),
      ],
      waiting,
      mayCreate,
      (batch, item, budget, volume, held) =>
          _platformCopy(batch, byId[item.id]!, budget, volume, held, copy),
    );
  }

  Future<StagingResult> _stageShare(
    String batchId,
    List<IncomingItem> items,
    List<String> waiting,
    Future<bool> Function()? mayCreate,
    _CopyOne copyOne,
  ) async {
    final budget = _Budget.of(accountDirectory.path);
    await budget.locked(() async {
      if (budget.inflight == 0) budget.used = await stagedBytes();
      budget.inflight++;
    });
    try {
      if (budget.used >= bounds.maxBytes) return ShareRefused(waiting: waiting);
      if (mayCreate != null && !await mayCreate()) throw const StagingFenced();
      final batch = await beginBatch(batchId);
      return await _fill(batch, items, budget, mayCreate, copyOne);
    } finally {
      budget.inflight--;
    }
  }

  // Runs only on a batch this call just claimed, so a failure may delete it.
  Future<ShareStaged> _fill(
    StagingBatch batch,
    List<IncomingItem> items,
    _Budget budget,
    Future<bool> Function()? mayCreate,
    _CopyOne copyOne,
  ) async {
    final held = _Held();
    final taken = items.take(bounds.maxItems).toList();
    final staged = <StagedItem>[];
    final refused = <String, StagingRefusal>{};
    var mine = 0;
    try {
      for (final item in taken) {
        if (mayCreate != null && !await mayCreate()) {
          throw const StagingFenced();
        }
        final volume = _Volume.of(_volumeKey);
        await volume.begin(_freeSpace);
        final ({int size, StagingRefusal? refusal}) copy;
        try {
          // The free-space read above can take long: the generation may have
          // ended meanwhile, and no call to the platform follows if it did.
          if (mayCreate != null && !await mayCreate()) {
            throw const StagingFenced();
          }
          final room = volume.free - bounds.freeSpaceFloor - volume.spent;
          if (item.size >= 0) {
            if (item.size > room) {
              refused[item.id] = StagingRefusal.noSpace;
              continue;
            }
            if (budget.used + item.size > bounds.maxBytes) {
              refused[item.id] = StagingRefusal.cap;
              continue;
            }
          }
          copy = await copyOne(batch, item, budget, volume, held);
        } finally {
          volume.end();
        }
        if (copy.refusal != null) {
          refused[item.id] = copy.refusal!;
          continue;
        }
        mine += copy.size;
        staged.add(
          StagedItem(
            id: item.id,
            part: item.part,
            groupId: item.groupId,
            displayName: item.displayName,
            mediaType: item.mediaType,
            size: copy.size,
          ),
        );
      }
      if (mayCreate != null && !await mayCreate()) throw const StagingFenced();
      await batch._setManifest(
        batch.manifest._with(phase: StagingPhase.unconfirmed, items: staged),
      );
    } on Object catch (failure) {
      // The finished items' bytes go back only once the directory holding them
      // is gone; if it cannot be deleted they stay charged.
      var removed = true;
      // The share is over, whether or not its directory can be deleted.
      _forgetMade(batch.manifest.batchId);
      try {
        await batch.directory.delete(recursive: true);
        // What a copy in flight still held goes back with the finished items'.
        budget.used -= mine + held.bytes;
        _Volume.of(_volumeKey).spent -= mine + held.bytes;
      } on Object {
        // The original failure is the one to report, but a cancel is told that copies stay.
        removed = false;
      }
      if (!removed && failure is StagingCancelled) {
        throw const StagingCancelled(copiesStay: true);
      }
      rethrow;
    }
    return ShareStaged(
      batchId: batch.manifest.batchId,
      staged: staged,
      refused: refused,
      leftOut: items.length - taken.length,
      createdAt: batch.manifest.createdAt,
    );
  }

  Future<({int size, StagingRefusal? refusal})> _platformCopy(
    StagingBatch batch,
    PlatformItem item,
    _Budget budget,
    _Volume volume,
    _Held held,
    Future<PlatformCopy> Function(PlatformCall call) copy,
  ) async {
    // Read and reserved with no await in between: no other copy of this
    // isolate can spend what this one is about to be given.
    final capRoom = bounds.maxBytes - budget.used;
    final spaceRoom = volume.free - bounds.freeSpaceFloor - volume.spent;
    final reserve = capRoom < spaceRoom ? capRoom : spaceRoom;
    if (reserve <= 0) {
      return (
        size: 0,
        refusal: spaceRoom <= 0 ? StagingRefusal.noSpace : StagingRefusal.cap,
      );
    }
    budget.used += reserve;
    volume.spent += reserve;
    held.bytes = reserve;
    void giveBack(int bytes) {
      budget.used -= bytes;
      volume.spent -= bytes;
      held.bytes -= bytes;
    }

    final answer = await copy(
      PlatformCall(
        item: item,
        directory: batch.directory,
        capRoom: capRoom,
        spaceRoom: spaceRoom,
        touchLease: batch.touchLease,
      ),
    );
    switch (answer) {
      case PlatformSkipped(:final refusal):
        giveBack(reserve);
        return (size: 0, refusal: refusal);
      case PlatformCancelled():
        // The reservation goes back with the batch, once it is deleted.
        throw const StagingCancelled();
      case PlatformCopied(:final size):
        // The disk is the truth: a file that is not there, a link, or of
        // another length than the platform says loses the batch.
        final path = '${batch.directory.path}/${item.id}';
        if (size < 0 ||
            size > reserve ||
            FileSystemEntity.typeSync(path, followLinks: false) !=
                FileSystemEntityType.file ||
            File(path).lengthSync() != size) {
          throw const PlatformCopyFailed('bad_result');
        }
        giveBack(reserve - size);
        held.bytes = 0;
        await batch.touchLease();
        return (size: size, refusal: null);
    }
  }

  static const int _flushEvery = 512 * 1024;

  // The budget is checked and spent before each chunk is written, with no
  // await in between, so concurrent copies cannot both claim the same bytes.
  // The flush after every few hundred KiB pauses the stream: memory stays
  // bounded whatever the stream's length.
  //
  // What a copy has charged goes back exactly once, and only after its bytes
  // are gone: the stream cancelled and awaited, the sink closed, the partial
  // file deleted. Until then another copy must not be able to spend the room
  // the file still takes. When the deletion fails the charge stays: both
  // ledgers are read again from disk the next time no copy is in flight, which
  // counts the file for as long as it exists and not after the sweeper has
  // removed it.
  Future<({int size, StagingRefusal? refusal})> _copy(
    StagingBatch batch,
    IncomingItem item,
    _Budget budget,
    _Volume volume,
  ) async {
    final target = File('${batch.directory.path}/${item.id}');
    final temp = File('${target.path}.tmp');
    final sink = temp.openWrite();
    var written = 0, pending = 0;
    var beat = now();
    StagingRefusal? refusal;

    // Closes the sink, deletes the partial file and only then gives back what
    // it was charged. A deletion that throws leaves the charge in place.
    Future<void> discard() async {
      try {
        await sink.close();
      } on Object {
        // The failure being handled is the one to report.
      }
      if (temp.existsSync()) await temp.delete();
      budget.used -= written;
      volume.spent -= written;
      written = 0;
    }

    try {
      await for (final chunk in item.open()) {
        final noSpace =
            volume.spent + chunk.length > volume.free - bounds.freeSpaceFloor;
        if (noSpace || budget.used + chunk.length > bounds.maxBytes) {
          refusal = noSpace ? StagingRefusal.noSpace : StagingRefusal.cap;
          break;
        }
        budget.used += chunk.length;
        volume.spent += chunk.length;
        written += chunk.length;
        sink.add(chunk);
        pending += chunk.length;
        if (pending >= _flushEvery) {
          await sink.flush();
          pending = 0;
        }
        if (now().difference(beat) >= const Duration(seconds: 30)) {
          beat = now();
          await batch.touchLease();
        }
      }
      await sink.close();
      if (refusal == null) {
        await batch.touchLease();
        await temp.rename(target.path);
        return (size: written, refusal: null);
      }
    } on Object {
      try {
        await discard();
      } on Object {
        // Still on disk: the charge stays, the original failure is reported.
      }
      rethrow;
    }
    await discard();
    return (size: 0, refusal: refusal);
  }
}
