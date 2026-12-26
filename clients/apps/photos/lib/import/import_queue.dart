import 'dart:convert';
import 'dart:math';

import 'package:drift/drift.dart';

import '../backup/account_scope.dart';
import 'import_database.dart';
import 'import_errors.dart';
import 'import_reasons.dart';
import 'send_gate.dart';

export '../backup/account_scope.dart';
export 'import_database.dart'
    show
        ImportBatchRow,
        ImportItemRow,
        LandingFolderRow,
        importItemParts,
        importItemStates;
export 'import_errors.dart';
export 'send_gate.dart';

/// What a planning write did.
enum PlanWrite {
  /// The row was written.
  applied,

  /// The item was restaged since the work began: the work belongs to bytes that
  /// are gone and nothing of it was written.
  stale,

  /// The item had already left the undecided states.
  alreadyDecided,
}

/// Which `POST /files` body a create key belongs to.
enum CreateBody {
  /// The body with `on_conflict: "fail"` (`create_key`).
  fail,

  /// The body with `on_conflict: "rename"` (`create_key_rename`).
  rename,
}

/// Why a create key is replaced: the only authorised recoveries.
enum CreateKeyReplacement {
  /// The server answered 422 `idempotency-key-reused` and the client then
  /// listed the folder and found nothing of the item.
  reuseReconciled('reuse_reconciled'),

  /// The person retried an item the client could not confirm.
  userRetry('user_retry'),

  /// The landing folder changed after a create was claimed for the old one,
  /// and the old folder was read back first: nothing of the item was there.
  parentChanged('parent_changed'),

  /// The server answered the create 404 (no claim on the blob): nothing was
  /// created, and the server replays that answer for the same key.
  notFound('not_found'),

  /// The server refused the create for the caller's rights (403): nothing was
  /// created, and the server replays that answer for the same key.
  refused('refused');

  const CreateKeyReplacement(this.code);

  /// The fixed code stored in `key_replaced`.
  final String code;
}

/// An item as a step began: what every write of that step must still find.
///
/// A key belongs to one body, and a body to one landing folder and one set of
/// bytes. A write whose identity no longer matches belongs to something that
/// is gone (a restage, a replaced folder, a rotated key) and writes nothing.
final class StepIdentity {
  /// An identity of the given parts.
  const StepIdentity({
    required this.createKey,
    required this.renameKey,
    required this.blake3,
    required this.folder,
  });

  /// `create_key` of the item.
  final String createKey;

  /// `create_key_rename` of the item, null while it has none.
  final String? renameKey;

  /// The hash of the staged copy.
  final String? blake3;

  /// The landing folder the batch pointed at.
  final String? folder;

  /// The identity of [row], an item of [batch].
  factory StepIdentity.of(ImportItemRow row, ImportBatchRow? batch) =>
      StepIdentity(
        createKey: row.createKey,
        renameKey: row.createKeyRename,
        blake3: row.blake3,
        folder: batch?.landingFolder,
      );

  /// This identity once the item has the rename key [key].
  StepIdentity withRenameKey(String key) => StepIdentity(
    createKey: createKey,
    renameKey: key,
    blake3: blake3,
    folder: folder,
  );

  /// This identity after the keys were replaced by [createKey] (and none for
  /// the rename body).
  StepIdentity withKeys(String createKey) => StepIdentity(
    createKey: createKey,
    renameKey: null,
    blake3: blake3,
    folder: folder,
  );
}

/// The item and step a batch-level check is run for: a write the check makes
/// because of what it found applies only while the item is still that one, in
/// that step.
final class ItemGuard {
  /// A guard for [itemId] as [identity] names it, in [state].
  const ItemGuard(this.itemId, this.identity, {this.state = 'linking'});

  /// The item.
  final String itemId;

  /// What the step began with.
  final StepIdentity identity;

  /// The state the item must still be in.
  final String state;
}

/// The names of a Live Photo group's unsent parts as a plan read them, and the
/// folder and keys they belonged to ([ImportQueue.commitGroupNames] checks
/// them again before it writes anything).
final class GroupNameSnapshot {
  const GroupNameSnapshot._({
    required this.batchId,
    required this.groupId,
    required this.folder,
    required this.parts,
  });

  /// The batch.
  final String batchId;

  /// The group.
  final String groupId;

  /// The landing folder the batch pointed at.
  final String? folder;

  /// The parts by item id: their create key and name.
  final Map<String, ({String createKey, String displayName})> parts;
}

/// What stands between a step and its request.
enum SendClaimKind {
  /// Send; [SendClaim.key] is the key of the body.
  go,

  /// The item changed since the step began (restage, other folder, rotated key,
  /// decided another way): send nothing.
  stale,

  /// The item is not in the step's state.
  notDue,

  /// The batch may not import now: held, or its folder is not verified
  /// ([SendClaim.reason]).
  blocked,

  /// The item waits ([SendClaim.reason], [SendClaim.retryAt]; none for a
  /// sign-in).
  waiting,

  /// A create was claimed for another folder than the batch has now
  /// ([SendClaim.oldParent]): its outcome is read back before anything is sent.
  reconcile,
}

/// The answer to [ImportQueue.claimStep].
final class SendClaim {
  const SendClaim._(
    this.kind, {
    this.key,
    this.name,
    this.reason,
    this.retryAt,
    this.oldParent,
  });

  /// What to do.
  final SendClaimKind kind;

  /// The idempotency key to send under, for [SendClaimKind.go] of a create.
  final String? key;

  /// The file name the create body carries, for [SendClaimKind.go] of a create:
  /// the name stored for the item as the claim transaction read it. A body is
  /// built from this and nothing read earlier, so the body of a key is always
  /// the stored one.
  final String? name;

  /// The named cause, when blocked or waiting.
  final String? reason;

  /// When a waiting step is due again.
  final DateTime? retryAt;

  /// The folder an earlier create was claimed for, when it must be reconciled.
  final String? oldParent;
}

/// What the person acknowledged about an album's audience (design D7): the
/// album, the role and the `shared` flag the list showed, and when. It is
/// stored in `import_batch.album_ack` and asked again when any of it differs
/// from what the live list says.
final class AudienceAck {
  /// An acknowledgement of [albumId] shown with [role] and [shared] at [at].
  const AudienceAck({
    required this.albumId,
    required this.role,
    required this.shared,
    required this.at,
  });

  /// The album the person saw.
  final String albumId;

  /// The role the list showed for it.
  final String role;

  /// Whether the list said the album is shared.
  final bool shared;

  /// When it was acknowledged.
  final DateTime at;

  /// How far ahead of the clock an acknowledgement may be dated.
  static const clockSkew = Duration(minutes: 5);

  /// Whether [at] can be a time the person acknowledged at: not after [now]
  /// (allowing [clockSkew]) and not before the batch existed at [createdAt]. An
  /// acknowledgement outside that is not trusted and is asked for again.
  bool plausible(DateTime now, DateTime createdAt) =>
      !at.isAfter(now.add(clockSkew)) && !at.isBefore(createdAt);

  /// The stored form.
  String encode() => jsonEncode({
    'album': albumId,
    'role': role,
    'shared': shared,
    'at': at.toUtc().millisecondsSinceEpoch,
  });

  /// The acknowledgement in [stored], or null when there is none or it cannot
  /// be read (then the person is asked again).
  static AudienceAck? parse(String? stored) {
    if (stored == null) return null;
    try {
      final j = jsonDecode(stored);
      if (j is! Map<String, Object?>) return null;
      final album = j['album'];
      final role = j['role'];
      final shared = j['shared'];
      final at = j['at'];
      if (album is! String ||
          role is! String ||
          shared is! bool ||
          at is! int ||
          at < 0) {
        return null;
      }
      return AudienceAck(
        albumId: album,
        role: role,
        shared: shared,
        at: DateTime.fromMillisecondsSinceEpoch(at, isUtc: true),
      );
    } on Object {
      // Any unreadable value (a time out of range included) is asked again.
      return null;
    }
  }
}

/// Everything a verdict about an album's audience was made for: the batch, its
/// household, the album, the role and the exact acknowledgement stored (value
/// and timestamp). An add goes only while the batch still shows exactly this,
/// so a verdict never outlives a change of album, role or acknowledgement.
final class AlbumConsent {
  /// A consent of the given parts.
  const AlbumConsent({
    required this.server,
    required this.account,
    required this.batchId,
    required this.householdId,
    required this.albumId,
    required this.albumRole,
    required this.ack,
  });

  /// The consent [batch] shows now.
  factory AlbumConsent.of(ImportBatchRow batch) => AlbumConsent(
    server: batch.server,
    account: batch.account,
    batchId: batch.id,
    householdId: batch.householdId,
    albumId: batch.albumId,
    albumRole: batch.albumRole,
    ack: batch.albumAck,
  );

  /// The server the batch belongs to.
  final String server;

  /// The account on that server.
  final String account;

  /// The batch.
  final String batchId;

  /// The household it is bound to.
  final String householdId;

  /// The album the batch points at.
  final String? albumId;

  /// The role the person confirmed.
  final String? albumRole;

  /// `album_ack` as stored.
  final String? ack;

  @override
  bool operator ==(Object other) =>
      other is AlbumConsent &&
      other.server == server &&
      other.account == account &&
      other.batchId == batchId &&
      other.householdId == householdId &&
      other.albumId == albumId &&
      other.albumRole == albumRole &&
      other.ack == ack;

  @override
  int get hashCode => Object.hash(
    server,
    account,
    batchId,
    householdId,
    albumId,
    albumRole,
    ack,
  );
}

/// An item as an album step began: the add key belongs to one album's request
/// body, so a write after the album was changed (a new key) or the item was
/// replaced writes nothing.
final class AlbumIdentity {
  /// An identity of the given parts.
  const AlbumIdentity({
    required this.addKey,
    required this.albumId,
    required this.createKey,
    this.epoch,
    this.isCurrent,
  });

  /// The generation the step was bound to by its caller: every claim and result
  /// of the step is written only while the account is still on it (a handle
  /// that moved on with [ImportQueue.recoverAfterSignIn] does not count). Null:
  /// the handle's own.
  final int? epoch;

  /// Whether the caller's run is still the live one, asked right before each
  /// request of the step. Null: always.
  final bool Function()? isCurrent;

  /// This identity, bound to the caller's [epoch] and [isCurrent].
  AlbumIdentity bound({int? epoch, bool Function()? isCurrent}) =>
      AlbumIdentity(
        addKey: addKey,
        albumId: albumId,
        createKey: createKey,
        epoch: epoch,
        isCurrent: isCurrent,
      );

  /// `add_key` of the item.
  final String addKey;

  /// The album the batch pointed at.
  final String? albumId;

  /// `create_key` of the item (it changes with a restage).
  final String createKey;

  /// The identity of [row], an item of [batch].
  factory AlbumIdentity.of(ImportItemRow row, ImportBatchRow? batch) =>
      AlbumIdentity(
        addKey: row.addKey,
        albumId: batch?.albumId,
        createKey: row.createKey,
      );
}

/// What an album step saw of its item when it claimed it: the state and the
/// wait it was in. A write of the step is applied only while the item still
/// shows exactly this, so an older answer (a lookup that missed, an error that
/// arrived late) never overwrites what a newer run advanced or a wait it set.
final class AlbumSnapshot {
  /// A snapshot of the given parts.
  const AlbumSnapshot({
    required this.state,
    required this.reason,
    required this.attempts,
    required this.nextAttemptAt,
  });

  /// The snapshot of [row].
  factory AlbumSnapshot.of(ImportItemRow row) => AlbumSnapshot(
    state: row.state,
    reason: row.reason,
    attempts: row.attempts,
    nextAttemptAt: row.nextAttemptAt,
  );

  /// `state` of the item.
  final String state;

  /// `reason` of the wait, if any.
  final String? reason;

  /// `attempts` of the step.
  final int attempts;

  /// `next_attempt_at`, milliseconds since the epoch.
  final int? nextAttemptAt;

  /// Whether [row] still shows what this snapshot saw.
  bool matches(ImportItemRow row) =>
      row.state == state &&
      row.reason == reason &&
      row.attempts == attempts &&
      row.nextAttemptAt == nextAttemptAt;
}

/// The answer to [ImportQueue.claimAlbumStep].
final class AlbumClaim {
  const AlbumClaim._(
    this.kind, {
    this.reason,
    this.retryAt,
    this.item,
    this.waitingSince,
  });

  /// What to do; [SendClaimKind.go] for a request, [SendClaimKind.reconcile]
  /// is not used.
  final SendClaimKind kind;

  /// The named cause, when blocked or waiting.
  final String? reason;

  /// When a waiting step is due again.
  final DateTime? retryAt;

  /// The item as it was claimed, for [SendClaimKind.go].
  final ImportItemRow? item;

  /// When the wait for the asset began, for [SendClaimKind.go].
  final DateTime? waitingSince;
}

/// What [ImportQueue.sendToUpload] did.
enum UploadSend {
  /// The item is `uploading` again.
  sent,

  /// The server said the blob was missing too often: the item is `held`.
  held,

  /// The item changed since the step began; nothing was written.
  stale,
}

/// How often a create may find the blob missing before the item is held.
const maxBlobMisses = 3;

/// Why a sign-out was not given the teardown of the account.
enum TeardownRefusal {
  /// Another sign-out owns it and its lease has not run out.
  active,

  /// The handle was opened under an older epoch: the account signed out and in
  /// again since, so a stop made through it would reach the new session's work.
  stale,

  /// The caller owned it and no longer does (a later step, not the first).
  lost,
}

/// The teardown of an account, as one sign-out holds it.
final class Teardown {
  const Teardown._(this.token, this.stopped);

  /// Proves ownership; every destructive step and the end of the sign-out
  /// present it. Never logged.
  final String token;

  /// What each batch stopped, by batch id.
  final Map<String, ({int items, List<String> uploadPaths})> stopped;
}

/// What the app has been asked to import and how far each file got
/// (`photos-share-import` D3), for one [AccountScope].
///
/// The caller supplies the [QueryExecutor] and so chooses the file, normally
/// inside the account's own folder. A queue never answers for another account:
/// batches and landing folders must match [scope], and there is no query across
/// scopes.
///
/// Drift's generated row classes print their field values in `toString`; do
/// not log them. The queue's own exceptions print fixed codes only.
final class ImportQueue {
  ImportQueue._(
    this.scope,
    this._db,
    this._newKey,
    this._conditions,
    this._epoch,
  );

  /// The server and account this queue answers for.
  final AccountScope scope;
  final ImportDatabase _db;
  final String Function() _newKey;
  final SendConditionsReader? _conditions;

  static const int _drawLimit = 16;

  // The epoch of the scope row this handle was opened (or recovered) under.
  int _epoch;
  bool _closing = false;

  /// Whether this handle is closed for the sign-out: it takes no new batch,
  /// item or landing folder. This is the fast path of the fence; the fence
  /// itself is in the database ([cancelAll]).
  bool get isClosing => _closing;

  /// The epoch this handle works under (see [recoverAfterSignIn]). The staging
  /// area of the account is built with it, so a teardown of this epoch can only
  /// delete this epoch's staging and older, never a later session's.
  int get epoch => _epoch;

  /// The account signs out through this handle: it takes no new batch, item or
  /// landing folder from now on, even before the fence is written. One way for
  /// the handle.
  void closeForSignOut() => _closing = true;

  // Whether a write may not go on: this handle is closed, the scope row says
  // the account is signing out (set by any handle on the file, also one opened
  // after it), or the row has moved on to another epoch (the sign-out ended or
  // the account signed in again since this handle was opened). Asked inside
  // the transaction of each write that makes new work.
  Future<bool> _fenced() async {
    if (_closing) return true;
    final row = await _db
        .customSelect('SELECT signing_out, epoch FROM import_scope')
        .getSingle();
    return row.read<int>('signing_out') != 0 ||
        row.read<int>('epoch') != _epoch;
  }

  /// Whether this handle may no longer make new work: it is closed, the account
  /// is signing out (set by any handle on the file) or the epoch moved on. A
  /// caller about to create files for this generation asks before each one.
  Future<bool> isFenced() => _fenced();

  Future<void> _requireOpen() async {
    if (await _fenced()) throw const ImportAccountClosing();
  }

  // Whether the teardown is still [teardown]'s, inside the transaction of the
  // caller: the token is the one in the scope row and the row is still on the
  // epoch this handle was opened under. A match changes nothing.
  Future<void> _requireTeardown(String teardown) async {
    final held = await _db.customUpdate(
      'UPDATE import_scope SET id = id '
      'WHERE teardown_owner = ?1 AND epoch = ?2',
      variables: [Variable.withString(teardown), Variable.withInt(_epoch)],
    );
    if (held == 0) throw const ImportTeardownLost();
  }

  /// The sign-out ended: the fence is lifted, the epoch advanced and the
  /// teardown released, so no handle opened before it writes again; one opened
  /// after it does. Only the owner of the teardown ends it ([teardown] is its
  /// token), and only when nothing of the account is left. Throws
  /// [ImportTeardownLost] otherwise, and changes nothing. This handle stays
  /// closed.
  Future<void> endSignOut(String teardown) => _txOwn(() async {
    await _requireTeardown(teardown);
    await _db.customStatement(
      'UPDATE import_scope SET signing_out = 0, epoch = epoch + 1, '
      'teardown_owner = NULL, teardown_lease_at = NULL',
    );
  });

  /// The account signed in again on this handle, after a sign-out that has
  /// ended: the handle works under the current epoch from now on (it is the same
  /// as opening a new one). Refused with [ImportAccountClosing] while a sign-out
  /// is under way or did not finish (the fence stands, whether or not its
  /// teardown is live): its cleanup runs to the end first, by signing out again,
  /// so that nothing of it is ever mixed with the new session's work.
  Future<void> recoverAfterSignIn() => _txOwn(() async {
    final row = await _db
        .customSelect('SELECT signing_out, epoch FROM import_scope')
        .getSingle();
    if (row.read<int>('signing_out') != 0) throw const ImportAccountClosing();
    _epoch = row.read<int>('epoch');
    _closing = false;
  });

  // A batch that was cancelled, or is gone, owns nothing that may still be
  // written (design D12): every write, claim and send for it is refused.
  static bool _ended(ImportBatchRow? owner) =>
      owner == null || owner.state == 'cancelled';

  /// Opens (creating on first use) the queue on [executor].
  ///
  /// [newKey] draws idempotency keys; the default is 128 random bits. Throws
  /// [ImportSchemaTooNew] when the file was written by a newer app and
  /// [ImportScopeMismatch] when it already holds a batch or landing folder of
  /// another scope; any driver failure becomes an [ImportReadFailed]. The
  /// executor is closed on every failure path and the file is left untouched.
  static Future<ImportQueue> open(
    QueryExecutor executor,
    AccountScope scope, {
    String Function()? newKey,
    SendConditionsReader? conditions,
  }) async {
    final db = ImportDatabase(executor);
    try {
      await _pinScope(db, scope);
      final foreign = await _mapDriverErrors(() async {
        final other = '(server <> ?1 OR account <> ?2)';
        final vars = [
          Variable.withString(scope.server),
          Variable.withString(scope.account),
        ];
        final rows = await db
            .customSelect(
              'SELECT 1 FROM import_batch WHERE $other UNION ALL '
              'SELECT 1 FROM landing_folder WHERE $other LIMIT 1',
              variables: vars,
            )
            .get();
        return rows.isNotEmpty;
      }, (type) => ImportReadFailed(causeType: type));
      if (foreign) throw const ImportScopeMismatch();
    } on Object {
      try {
        await db.close();
      } on Object {
        // The original failure is the one to report.
      }
      rethrow;
    }
    final epoch = await _mapDriverErrors(
      () async =>
          (await db.customSelect('SELECT epoch FROM import_scope').getSingle())
              .read<int>('epoch'),
      (type) => ImportReadFailed(causeType: type),
    );
    return ImportQueue._(scope, db, newKey ?? _randomKey, conditions, epoch);
  }

  // The first open writes the scope; every open reads it back and refuses any
  // other. INSERT OR IGNORE inside one transaction, and a primary key that
  // admits one row, mean two first opens cannot both win.
  static Future<void> _pinScope(ImportDatabase db, AccountScope scope) =>
      _mapDriverErrors(
        () => db.transaction(() async {
          await db.customStatement(
            'INSERT OR IGNORE INTO import_scope (id, server, account) '
            'VALUES (1, ?, ?)',
            [scope.server, scope.account],
          );
          final pinned = await db
              .customSelect('SELECT server, account FROM import_scope')
              .getSingle();
          if (pinned.read<String>('server') != scope.server ||
              pinned.read<String>('account') != scope.account) {
            throw const ImportScopeMismatch();
          }
        }),
        (type) => ImportReadFailed(causeType: type),
      );

  /// Opens the queue on [executor] to LOOK at it, and writes nothing: no scope is pinned, no
  /// table is made, no migration runs and no epoch moves. The executor must be read-only (the
  /// viewer's opener passes a handle opened read-only), so any write through the returned queue
  /// fails; this method never relies on that and never issues one itself.
  ///
  /// It fails closed, closing [executor], when the file is not exactly this build's queue of
  /// [scope]: its tables and their columns differ from the schema ([ImportReadFailed]), it has
  /// no pinned scope row (an empty or never-used database, [ImportReadFailed]), the pinned
  /// scope is another server or account ([ImportScopeMismatch]), or its account is signing out
  /// ([ImportAccountClosing], the fence the sign-out wrote). The queue it returns works under
  /// the epoch the file has now.
  static Future<ImportQueue> openViewing(
    QueryExecutor executor,
    AccountScope scope,
  ) async {
    final db = ImportDatabase(executor);
    try {
      final epoch = await _mapDriverErrors(() async {
        await _requireExactSchema(db);
        final rows = await db
            .customSelect(
              'SELECT server, account, epoch, signing_out FROM import_scope',
            )
            .get();
        if (rows.length != 1) {
          throw const ImportReadFailed(causeType: 'NoScope');
        }
        final row = rows.single;
        if (row.read<String>('server') != scope.server ||
            row.read<String>('account') != scope.account) {
          throw const ImportScopeMismatch();
        }
        if (row.read<int>('signing_out') != 0) {
          throw const ImportAccountClosing();
        }
        return row.read<int>('epoch');
      }, (type) => ImportReadFailed(causeType: type));
      return ImportQueue._(scope, db, _randomKey, null, epoch);
    } on Object {
      try {
        await db.close();
      } on Object {
        // The original failure is the one to report.
      }
      rethrow;
    }
  }

  // The file's tables, and the columns of each, are exactly the schema's: nothing missing and
  // nothing extra, so a foreign or altered database is never read as a queue.
  static Future<void> _requireExactSchema(ImportDatabase db) async {
    final found = {
      for (final r
          in await db
              .customSelect(
                "SELECT name FROM sqlite_master WHERE type = 'table' "
                "AND name NOT LIKE 'sqlite_%'",
              )
              .get())
        r.read<String>('name'),
    };
    final expected = {for (final t in db.allTables) t.actualTableName};
    if (found.length != expected.length || !found.containsAll(expected)) {
      throw const ImportReadFailed(causeType: 'Schema');
    }
    for (final t in db.allTables) {
      final columns = {
        for (final r
            in await db
                .customSelect('PRAGMA table_info(${t.actualTableName})')
                .get())
          r.read<String>('name'),
      };
      final wanted = {for (final c in t.$columns) c.name};
      if (columns.length != wanted.length || !columns.containsAll(wanted)) {
        throw const ImportReadFailed(causeType: 'Schema');
      }
    }
  }

  /// The underlying database, for sibling queue code and tests.
  ImportDatabase get database => _db;

  /// Records a batch of [owner]; refuses one of another server or account.
  Future<ImportBatchRow> createBatch({
    required String id,
    required AccountScope owner,
    required String householdId,
    required DateTime createdAt,
    DateTime? confirmedAt,
    String? albumId,
    String? albumRole,
    bool cellularOk = false,
  }) async {
    if (owner != scope) throw const ImportScopeMismatch();
    return _txOwn(() async {
      await _requireOpen();
      await _db
          .into(_db.importBatches)
          .insert(
            ImportBatchesCompanion.insert(
              id: id,
              createdAt: _ms(createdAt),
              confirmedAt: Value(confirmedAt == null ? null : _ms(confirmedAt)),
              server: owner.server,
              account: owner.account,
              householdId: householdId,
              albumId: Value(albumId),
              albumRole: Value(albumRole),
              cellularOk: Value(cellularOk),
            ),
          );
      return (_db.select(
        _db.importBatches,
      )..where((b) => b.id.equals(id))).getSingle();
    });
  }

  /// The person allowed (or took back) mobile data for batch [id] only. No
  /// other batch changes, and a batch that is missing or belongs to another
  /// account changes nothing: returns whether a batch of this account was
  /// updated.
  Future<bool> allowCellular(String id, {required bool allowed}) => _tx(
    () async =>
        await (_db.update(_db.importBatches)..where(
              (b) =>
                  b.id.equals(id) &
                  _ownBatch(b) &
                  b.state.equals('cancelled').not(),
            ))
            .write(ImportBatchesCompanion(cellularOk: Value(allowed))) >
        0,
  );

  // The request-level gate (design D10, D11): why [owner] may send nothing at
  // this moment, from the conditions as they are now. It fails closed: a queue
  // opened without a reader, or a reader that fails, sends nothing.
  String? _sendBlock(ImportBatchRow owner) {
    final read = _conditions;
    if (read == null) return 'no_conditions';
    final SendConditions now;
    try {
      now = read();
    } on Object {
      return 'conditions_unavailable';
    }
    final block = sendBlock(
      scope: scope,
      householdId: owner.householdId,
      cellularOk: owner.cellularOk,
      now: now,
    );
    // A session reason comes first: whether a request of this batch may go out
    // under the session is asked of the session, whatever state the batch is in.
    if (block != null && sessionBlocks.contains(block)) return block;
    return owner.state == 'cancelled' ? 'cancelled' : block;
  }

  /// Why batch [id] may make no request now (`account_mismatch`,
  /// `household_mismatch`, `offline`, `roaming`, `waiting_for_wifi`,
  /// `no_conditions`, `conditions_unavailable`, `cancelled` for a batch the
  /// person cancelled, or `batch_unknown` for a batch that is missing, deleted
  /// or belongs to another account), or null. A step
  /// that talks to the server for a whole batch (a plan, a folder check, a
  /// listing) asks this before each request; a step of one item is gated by its
  /// claim.
  Future<String?> sendBlockFor(String id) async {
    final owner = await batch(id);
    return owner == null ? 'batch_unknown' : _sendBlock(owner);
  }

  /// The batch [id], or null.
  Future<ImportBatchRow?> batch(String id) => _read(
    () => (_db.select(
      _db.importBatches,
    )..where((b) => b.id.equals(id) & _ownBatch(b))).getSingleOrNull(),
  );

  /// Runs [body] as one transaction: a failure leaves none of its writes.
  Future<T> atomically<T>(Future<T> Function() body, {int? epoch}) =>
      _tx(body, epoch: epoch);

  /// Every batch of this queue's scope, oldest first.
  Future<List<ImportBatchRow>> batches() => _read(
    () =>
        (_db.select(_db.importBatches)
              ..where(_ownBatch)
              ..orderBy([(b) => OrderingTerm.asc(b.createdAt)]))
            .get(),
  );

  /// Adds a staged file to [batchId].
  ///
  /// The row is born with its `create_key` and `add_key`, so no request that
  /// uses them can be sent before they are stored.
  Future<ImportItemRow> addItem({
    required String id,
    required String batchId,
    required String part,
    required String stagedName,
    required String displayName,
    required String mediaType,
    required int size,
    String? groupId,
  }) => _txOwn(() async {
    final batch = await (_db.select(
      _db.importBatches,
    )..where((b) => b.id.equals(batchId) & _ownBatch(b))).getSingleOrNull();
    if (batch == null) throw const ImportUnknownBatch();
    if (batch.state == 'cancelled') throw const ImportBatchCancelled();
    await _requireOpen();
    final createKey = await _freshKey(const {});
    final addKey = await _freshKey({createKey});
    await _db
        .into(_db.importItems)
        .insert(
          ImportItemsCompanion.insert(
            id: id,
            batchId: batchId,
            groupId: Value(groupId),
            part: part,
            stagedName: stagedName,
            displayName: displayName,
            mediaType: mediaType,
            size: size,
            createKey: createKey,
            addKey: addKey,
          ),
        );
    return _requireItem(id);
  });

  /// The item [id], or null.
  Future<ImportItemRow?> item(String id) => _read(
    () => (_db.select(
      _db.importItems,
    )..where((i) => i.id.equals(id) & _ownItem(i))).getSingleOrNull(),
  );

  /// The parts of group [groupId] in [batchId], in the order they were added.
  Future<List<ImportItemRow>> groupItems(String batchId, String groupId) =>
      _read(
        () =>
            (_db.select(_db.importItems)
                  ..where(
                    (i) =>
                        i.batchId.equals(batchId) &
                        i.groupId.equals(groupId) &
                        _ownItem(i),
                  )
                  ..orderBy([(i) => OrderingTerm.asc(i.rowId)]))
                .get(),
      );

  static const _unsentGroupStates = [
    'staged',
    'hashing',
    'waiting_network',
    'uploading',
    'linking',
    'held',
    'failed',
  ];

  /// The names of the live, unsent parts of group [groupId] as they stand now
  /// (a part that is `held` or `failed` and has not been claimed counts: it
  /// will be sent after a retry and must keep the stem of the others), or null
  /// when the names are fixed because some part has a claimed or linked body.
  /// The snapshot is what [commitGroupNames] checks again.
  Future<GroupNameSnapshot?> groupNameSnapshot(
    String batchId,
    String groupId,
  ) => _tx(() async {
    final owner = await batch(batchId);
    if (owner == null) return null;
    final parts = await groupItems(batchId, groupId);
    // A body in play (claimed, renamed or linked) fixes every name of the group.
    if (parts.any(
      (p) =>
          p.createParent != null ||
          p.createKeyRename != null ||
          p.fileId != null,
    )) {
      return null;
    }
    final live = [
      for (final p in parts)
        if (_unsentGroupStates.contains(p.state)) p,
    ];
    if (live.isEmpty) return null;
    return GroupNameSnapshot._(
      batchId: batchId,
      groupId: groupId,
      folder: owner.landingFolder,
      parts: {
        for (final p in live)
          p.id: (createKey: p.createKey, displayName: p.displayName),
      },
    );
  });

  /// Renames the parts of [snapshot] to [names] (item id to file name), all
  /// together, only if nothing the plan was made from has changed: the same
  /// folder, a batch that is not held, the same parts with the same keys and
  /// names, none of them claimed, renamed or linked meanwhile. Otherwise
  /// nothing is written and the plan is dropped. Returns whether it was
  /// committed.
  Future<bool> commitGroupNames(
    GroupNameSnapshot snapshot,
    Map<String, String> names,
  ) => _tx(() async {
    final current = await groupNameSnapshot(snapshot.batchId, snapshot.groupId);
    final owner = await batch(snapshot.batchId);
    if (current == null ||
        _ended(owner) ||
        owner!.state == 'held' ||
        current.folder != snapshot.folder ||
        current.parts.length != snapshot.parts.length ||
        names.length != snapshot.parts.length) {
      return false;
    }
    for (final e in snapshot.parts.entries) {
      final now = current.parts[e.key];
      if (now == null ||
          now.createKey != e.value.createKey ||
          now.displayName != e.value.displayName ||
          !names.containsKey(e.key)) {
        return false;
      }
    }
    for (final e in names.entries) {
      await _update(e.key, ImportItemsCompanion(displayName: Value(e.value)));
    }
    return true;
  });

  /// The person asked to retry [itemId]: an item that is `held` or `failed`
  /// goes on from its own step; one that waits on its step for storage
  /// (`insufficient_storage`) has the wait ended and is due at once. One the app could not confirm at the link
  /// (`unconfirmed`) takes a new create key once ([retryUnconfirmed]); any other
  /// goes back to `uploading` when it has its hash (the upload step finds out
  /// whether the server already holds the bytes), else to `staged`. An item
  /// that already has its Files entry, or is not held or failed, is left alone.
  /// The item's week for the 7-day prompt starts again at [now] ([holdUnfinished]).
  /// Returns whether the item was moved.
  Future<bool> retryPart(
    String itemId, {
    required DateTime now,
  }) => _tx(() async {
    final row = await _requireItem(itemId);
    // A cancelled batch is never taken up again.
    if (_ended(await batch(row.batchId))) return false;
    // A file or an asset it already has is never made again: the item is
    // past the upload and the link, and an album hold is not a retry of them.
    if (!ImportReasons.canDiscard(row.state, row.reason) ||
        row.fileId != null ||
        row.assetId != null) {
      return false;
    }
    if (ImportReasons.waitsForStorage(row.state, row.reason)) {
      // The step stays where it is, its upload kept: only the wait ends, and the step is due now.
      await _update(
        itemId,
        ImportItemsCompanion(
          reason: const Value(null),
          attempts: const Value(0),
          nextAttemptAt: const Value(null),
          retriedAt: Value(_ms(now)),
        ),
      );
      return true;
    }
    // A create was sent for the body in play only when a folder was claimed for it: an item the
    // upload could not confirm has none, and nothing of it is in Files to be doubled.
    if (row.state == 'held' &&
        _retryableByKey.contains(row.reason) &&
        row.createParent != null) {
      await retryUnconfirmed(itemId);
      await _update(itemId, ImportItemsCompanion(retriedAt: Value(_ms(now))));
      return true;
    }
    await _update(
      itemId,
      ImportItemsCompanion(
        // A refused library lookup (`access`) held the item before it was planned: it is planned
        // again (its hash is kept), so a photo the library already has is not made twice.
        state: Value(
          row.blake3 == null || row.reason == 'access' ? 'staged' : 'uploading',
        ),
        reason: const Value(null),
        attempts: const Value(0),
        blobMisses: const Value(0),
        nextAttemptAt: const Value(null),
        retriedAt: Value(_ms(now)),
      ),
    );
    return true;
  });

  /// The person discards [itemId] of [batchId]: an item that is `held` or `failed`, has neither its
  /// Files entry nor an asset and belongs to a batch that has not ended becomes `skipped` with the
  /// reason `discarded` (settled and left out, so the share can end), its upload key, path and waits
  /// forgotten. Nothing else of the batch is touched. Returns the row as it was, to delete its
  /// staged copy, or null when nothing was discarded (another batch's item, not waiting for the
  /// person, already linked, an ended batch).
  Future<ImportItemRow?> discardItem(String batchId, String itemId) =>
      _tx(() async {
        final row = await _itemOrNull(itemId);
        if (row == null || row.batchId != batchId) return null;
        if (_ended(await batch(batchId))) return null;
        if (!ImportReasons.canDiscard(row.state, row.reason) ||
            row.fileId != null ||
            row.assetId != null) {
          return null;
        }
        await _update(
          itemId,
          const ImportItemsCompanion(
            state: Value('skipped'),
            reason: Value('discarded'),
            uploadKey: Value(null),
            uploadPath: Value(null),
            nextAttemptAt: Value(null),
          ),
        );
        // Another file that is the same bytes was left out for this one: it is the share's copy now.
        final hash = row.blake3;
        if (hash != null) await _reopenTwins(batchId, hash, except: itemId);
        return row;
      });

  /// The items of [batchId], in the order they were added.
  Future<List<ImportItemRow>> items(String batchId) => _read(
    () =>
        (_db.select(_db.importItems)
              ..where((i) => i.batchId.equals(batchId) & _ownItem(i))
              ..orderBy([(i) => OrderingTerm.asc(i.rowId)]))
            .get(),
  );

  /// The items waiting for the person's decision, in the order they were added.
  Future<List<ImportItemRow>> heldItems() => _read(
    () =>
        (_db.select(_db.importItems)
              ..where((i) => i.state.equals('held') & _ownItem(i))
              ..orderBy([(i) => OrderingTerm.asc(i.rowId)]))
            .get(),
  );

  /// The shares with a file held because its week ran out ([holdUnfinished]), as of [now]. With
  /// [overdue] also those whose week ran out and that no run has held yet; this only reads.
  Future<Set<String>> heldForTheWeek(
    DateTime now, {
    Duration after = const Duration(days: 7),
    bool overdue = false,
  }) => _tx(() async {
    final notYetHeld = overdue
        ? 'UNION SELECT batch_id AS id FROM import_item WHERE state IN '
              "('staged', 'hashing', 'waiting_network', 'uploading', 'linking') "
              'AND ${_unfinishedWhere(null)}'
        : '';
    final rows = await _db
        .customSelect(
          'SELECT import_item.batch_id AS id FROM import_item '
          'JOIN import_batch ON import_batch.id = import_item.batch_id '
          "WHERE import_item.state = 'held' AND import_batch.state != 'cancelled' "
          'AND import_batch.server = ?2 AND import_batch.account = ?3 '
          "AND (import_item.reason = 'unfinished' OR (import_item.reason = 'unconfirmed' "
          'AND COALESCE(import_item.retried_at, import_batch.confirmed_at) <= ?1)) '
          '$notYetHeld',
          variables: [
            Variable.withInt(_ms(now.subtract(after))),
            Variable.withString(scope.server),
            Variable.withString(scope.account),
          ],
        )
        .get();
    return {for (final row in rows) row.read<String>('id')};
  });

  /// Holds every unfinished item whose week ran out for the person's decision (design A27), and
  /// returns how many it held. An item's week runs from its share's confirmation, or from the last
  /// time it started afresh ([ImportItems.retriedAt]: the person's Retry, or its share going on
  /// after a hold of its landing folder). It is [after] long, 7 days by default.
  ///
  /// Only an item with no Files entry and no asset is held, in a step before the link: one that has
  /// either keeps the bounds of its album step, and neither Retry nor Discard may touch it. A share
  /// that is itself held for the person (its landing folder) is left alone, as is a cancelled one.
  /// With [batchIds] only those shares are looked at. An item at the link that has a folder
  /// claimed for its create may already have its file on the server, and the server keeps the key
  /// of a create for a day only: it is held as `unconfirmed`, so its Retry takes a new key once and
  /// its Discard says the file may already be in the library; any other is `unfinished`.
  ///
  /// Nothing is deleted: the staged file stays until the person retries or discards the item
  /// (design D12).
  Future<int> holdUnfinished(
    DateTime now, {
    Duration after = const Duration(days: 7),
    Set<String>? batchIds,
  }) => _tx(() async {
    final due = _unfinishedWhere(batchIds);
    final variables = [
      Variable.withInt(_ms(now.subtract(after))),
      Variable.withString(scope.server),
      Variable.withString(scope.account),
      for (final id in batchIds ?? const <String>{}) Variable.withString(id),
    ];
    // The create that may have been sent first: the other update would take its `linking` away.
    final unconfirmed = await _db.customUpdate(
      "UPDATE import_item SET state = 'held', reason = 'unconfirmed' "
      "WHERE state = 'linking' AND create_parent IS NOT NULL AND $due",
      variables: variables,
      updates: {_db.importItems},
    );
    final unfinished = await _db.customUpdate(
      "UPDATE import_item SET state = 'held', reason = 'unfinished' "
      "WHERE state IN ('staged', 'hashing', 'waiting_network', 'uploading', 'linking') "
      'AND $due',
      variables: variables,
      updates: {_db.importItems},
    );
    return unconfirmed + unfinished;
  });

  static String _unfinishedWhere(Set<String>? batchIds) {
    final only = batchIds == null
        ? ''
        : 'AND id IN (${[for (var i = 0; i < batchIds.length; i++) '?${i + 4}'].join(', ')}) ';
    return 'file_id IS NULL AND asset_id IS NULL AND batch_id IN '
        '(SELECT id FROM import_batch WHERE confirmed_at IS NOT NULL '
        "AND state NOT IN ('cancelled', 'held') $only"
        'AND server = ?2 AND account = ?3) '
        'AND COALESCE(retried_at, (SELECT confirmed_at FROM import_batch '
        'WHERE import_batch.id = import_item.batch_id)) <= ?1';
  }

  // The states an item no longer leaves on its own: finished, left out or
  // stopped. A cancel leaves them as they are.
  static const _settled = {'done', 'skipped', 'failed', 'cancelled'};

  /// The person cancelled batch [id], or the account signed out: in one
  /// transaction the batch and every unfinished item of it become `cancelled`
  /// (a file already linked stays linked, its `file_id` and `asset_id` stay),
  /// the upload key, path and every wait are forgotten, and nothing of the batch
  /// is claimed again: a claim finds a state it does not serve, and a write of
  /// a step that was in flight finds the item no longer in its state and writes
  /// nothing. Returns how many items were stopped and the server paths of the
  /// uploads they had open, or null when there is no such batch. A second call
  /// stops nothing more.
  Future<({int items, List<String> uploadPaths})?> cancelBatch(
    String id, {
    int? epoch,
  }) => _tx(epoch: epoch, () async {
    final owner = await batch(id);
    if (owner == null) return null;
    final open = [
      for (final i in await items(id))
        if (!_settled.contains(i.state)) i,
    ];
    for (final i in open) {
      await _update(
        i.id,
        const ImportItemsCompanion(
          state: Value('cancelled'),
          reason: Value('cancelled'),
          uploadKey: Value(null),
          uploadPath: Value(null),
          nextAttemptAt: Value(null),
        ),
      );
    }
    await (_db.update(_db.importBatches)..where((b) => b.id.equals(id))).write(
      const ImportBatchesCompanion(
        state: Value('cancelled'),
        reason: Value('cancelled'),
      ),
    );
    return (
      items: open.length,
      uploadPaths: [
        for (final i in open)
          if (i.uploadPath != null) i.uploadPath!,
      ],
    );
  });

  /// Takes the teardown of this account and stops every batch of it, in ONE
  /// transaction ([cancelBatch] for each), so that no batch can still claim or
  /// send while another one is being torn down. In the same transaction it
  /// writes the fence of the sign-out into the scope row (`signing_out`), which
  /// every write that makes new work reads again in its own transaction: a handle
  /// opened before or after it, in this process or another, takes no batch, item
  /// or landing folder until [endSignOut].
  ///
  /// One teardown runs per account. It is refused, and nothing is written, when
  /// this handle was opened under an older epoch ([TeardownRefusal.stale]: the
  /// account signed out and in again since) or when another teardown holds a
  /// live lease ([TeardownRefusal.active]). A teardown whose lease ran out, or
  /// that its owner released, is taken over. The caller renews its lease through
  /// [holdTeardown] and releases it through [releaseTeardown].
  Future<({Teardown? teardown, TeardownRefusal? refusal})> beginTeardown({
    required DateTime now,
    required Duration lease,
    int? epoch,
  }) => _txOwn(() async {
    final row = await _db
        .customSelect(
          'SELECT epoch, teardown_owner, teardown_lease_at FROM import_scope',
        )
        .getSingle();
    final current = row.read<int>('epoch');
    if (current != _epoch || (epoch != null && current != epoch)) {
      return (teardown: null, refusal: TeardownRefusal.stale);
    }
    final owner = row.read<String?>('teardown_owner');
    final at = row.read<int?>('teardown_lease_at');
    if (owner != null && at != null) {
      // A clock moved back beyond the lease does not hold the account forever.
      final age = (now.millisecondsSinceEpoch - at).abs();
      if (age < lease.inMilliseconds) {
        return (teardown: null, refusal: TeardownRefusal.active);
      }
    }
    final token = _newTeardownToken();
    await _db.customStatement(
      'UPDATE import_scope SET signing_out = 1, teardown_owner = ?, '
      'teardown_lease_at = ?',
      [token, now.millisecondsSinceEpoch],
    );
    final stopped = <String, ({int items, List<String> uploadPaths})>{};
    for (final b in await batches()) {
      final one = await cancelBatch(b.id);
      if (one != null) stopped[b.id] = one;
    }
    return (teardown: Teardown._(token, stopped), refusal: null);
  });

  /// Writes ONLY the fence of the sign-out (`signing_out`) into the scope row, for generation
  /// [epoch] of this handle's own account, and nothing else: no batch is cancelled, nothing is
  /// deleted, the epoch and the teardown lease do not move, and no teardown is taken. It is the
  /// narrowest fallback for a sign-out whose marker could not be stored: a handle opened after
  /// it, or after a restart, finds the account fenced and makes no new work. It is one way: only
  /// [endSignOut], at the end of a complete cleanup, lifts it. False, with nothing written, when
  /// [epoch] is not this handle's generation or the row is no longer on it.
  Future<bool> writeFenceOnly({required int epoch}) => _txOwn(() async {
    if (epoch != _epoch) return false;
    final changed = await _db.customUpdate(
      'UPDATE import_scope SET signing_out = 1 '
      'WHERE epoch = ?1 AND server = ?2 AND account = ?3',
      variables: [
        Variable.withInt(epoch),
        Variable.withString(scope.server),
        Variable.withString(scope.account),
      ],
    );
    return changed > 0;
  });

  /// Proves that [teardown] is still the owner's and renews its lease to [now].
  /// False when it is not (another sign-out took it over, it ended, or the
  /// account signed in again), and then nothing destructive may go on.
  Future<bool> holdTeardown(String teardown, {required DateTime now}) =>
      _txOwn(() async {
        final held = await _db.customUpdate(
          'UPDATE import_scope SET teardown_lease_at = ?1 '
          'WHERE teardown_owner = ?2 AND epoch = ?3',
          variables: [
            Variable.withInt(now.millisecondsSinceEpoch),
            Variable.withString(teardown),
            Variable.withInt(_epoch),
          ],
        );
        return held > 0;
      });

  /// Gives the teardown up without ending the sign-out (its cleanup did not
  /// finish): the fence stays and the next sign-out takes over at once, without
  /// waiting for the lease. Nothing happens if [teardown] is no longer the
  /// owner's.
  Future<void> releaseTeardown(String teardown) => _txOwn(
    () => _db.customUpdate(
      'UPDATE import_scope SET teardown_owner = NULL, teardown_lease_at = NULL '
      'WHERE teardown_owner = ?1 AND epoch = ?2',
      variables: [Variable.withString(teardown), Variable.withInt(_epoch)],
    ),
  );

  static String _newTeardownToken() {
    final random = Random.secure();
    return [
      for (var i = 0; i < 16; i++)
        random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ].join();
  }

  /// Deletes batch [id] and its items, only once it is `cancelled` (its staging
  /// is gone). A batch in any other state is left alone. With [teardown] it runs
  /// only while that teardown is still the owner's, else it throws
  /// [ImportTeardownLost] and deletes nothing.
  Future<void> forgetBatch(String id, {String? teardown}) {
    Future<void> forget() async {
      if (teardown != null) await _requireTeardown(teardown);
      final owner = await batch(id);
      if (owner == null || owner.state != 'cancelled') return;
      await (_db.delete(
        _db.importItems,
      )..where((i) => i.batchId.equals(id))).go();
      await (_db.delete(_db.importBatches)..where((b) => b.id.equals(id))).go();
    }

    // Without a token it is an ordinary write of this generation; with one it
    // is the teardown's, checked by owner and epoch instead.
    return teardown == null ? _tx(forget) : _txOwn(forget);
  }

  /// Deletes the landing folder records of this account (it signed out), only
  /// while [teardown] is still the owner's: else it throws
  /// [ImportTeardownLost] and deletes nothing.
  Future<void> forgetLandingFolders(String teardown) => _txOwn(() async {
    await _requireTeardown(teardown);
    await (_db.delete(_db.landingFolders)..where(
          (f) =>
              f.server.equals(scope.server) & f.account.equals(scope.account),
        ))
        .go();
  });

  /// The key for the rename-on-conflict create of [itemId].
  ///
  /// The first call draws and stores it; every later call, also after a
  /// restart, returns the same key, because the rename body is fixed. This does
  /// not check that the item is still the one a step began with: a step draws
  /// its key through [claimStep], which does.
  Future<String> renameKeyFor(String itemId) => _tx(() async {
    final row = await _requireLive(itemId);
    final existing = row.createKeyRename;
    if (existing != null) return existing;
    final key = await _freshKey(const {});
    await _update(itemId, ImportItemsCompanion(createKeyRename: Value(key)));
    return key;
  });

  /// Records the hash and size of [itemId]'s staged copy.
  ///
  /// The same content again changes nothing. Different content is refused with
  /// [ImportContentChanged]: every key, the upload and the links of the item
  /// belong to the first content, and [restage] is the one way to new bytes.
  Future<void> recordHash(
    String itemId, {
    required String blake3,
    required int size,
  }) {
    if (!_hex64.hasMatch(blake3)) throw ArgumentError('blake3 is not hex');
    return _tx(() async {
      final row = await _requireLive(itemId);
      if (row.blake3 == null) {
        await _update(
          itemId,
          ImportItemsCompanion(blake3: Value(blake3), size: Value(size)),
        );
      } else if (row.blake3 != blake3 || row.size != size) {
        throw const ImportContentChanged();
      }
    });
  }

  /// Marks a staged item as being hashed. Any other state is left alone.
  ///
  /// Every planning write names the item's `create_key` as it was when the work
  /// started ([ifCreateKey]). [restage] draws a new one, so work that began on
  /// the old bytes finds a different key and is refused as [PlanWrite.stale]:
  /// nothing of it is written.
  Future<PlanWrite> beginHashing(
    String itemId, {
    required String ifCreateKey,
  }) => _moveItem(
    itemId,
    ifCreateKey: ifCreateKey,
    from: const ['staged'],
    to: 'hashing',
  );

  /// Takes an item whose hashing was stopped back to `staged`.
  Future<PlanWrite> abandonHashing(
    String itemId, {
    required String ifCreateKey,
  }) => _moveItem(
    itemId,
    ifCreateKey: ifCreateKey,
    from: const ['hashing'],
    to: 'staged',
  );

  /// Records the hash of [itemId]'s staged copy, only while the item still has
  /// [ifCreateKey] (see [beginHashing]).
  Future<PlanWrite> recordPlannedHash(
    String itemId, {
    required String ifCreateKey,
    required String blake3,
    required int size,
  }) {
    if (!_hex64.hasMatch(blake3)) throw ArgumentError('blake3 is not hex');
    return _tx(() async {
      final row = await _itemOrNull(itemId);
      if (row == null || _ended(await batch(row.batchId))) {
        return PlanWrite.stale;
      }
      if (row.createKey != ifCreateKey) return PlanWrite.stale;
      if (row.blake3 == null) {
        await _update(
          itemId,
          ImportItemsCompanion(blake3: Value(blake3), size: Value(size)),
        );
      } else if (row.blake3 != blake3 || row.size != size) {
        throw const ImportContentChanged();
      }
      return PlanWrite.applied;
    });
  }

  /// Records what the plan decided for an item that has not been decided yet
  /// (`staged` or `hashing`) and still has [ifCreateKey]; an item in any other
  /// state is left alone ([PlanWrite.alreadyDecided]), so a second run never
  /// decides twice.
  ///
  /// [state] is where the plan sends the item: `uploading` (bytes needed),
  /// `linking` (the household already stores them), `skipped` (the share holds
  /// the same bytes twice) or `held`. [reason] is a fixed code, never error
  /// text. A library hit goes through [decideInLibrary].
  Future<PlanWrite> decide(
    String itemId, {
    required String ifCreateKey,
    required String state,
    String? reason,
  }) {
    const allowed = {'uploading', 'linking', 'skipped', 'held'};
    if (!allowed.contains(state)) throw ArgumentError('not a plan state');
    return _moveItem(
      itemId,
      ifCreateKey: ifCreateKey,
      from: const ['staged', 'hashing'],
      to: state,
      reason: reason,
    );
  }

  /// Records that [itemId] repeats the bytes of [ofItem] and is left out, only
  /// if [ofItem] still stands for those bytes.
  ///
  /// The judgement was made against a snapshot of the share. Inside the write
  /// the representative is read again: it must be another item of the same
  /// batch that still has [ofCreateKey] (it was not restaged since), still has
  /// [blake3], and is not itself skipped. Otherwise nothing is written
  /// ([PlanWrite.stale]) and the twin stays undecided for the next run, which
  /// elects a representative from what the batch holds then. The twin must also
  /// still hold [blake3] and [ifCreateKey].
  Future<PlanWrite> decideDuplicate(
    String itemId, {
    required String ifCreateKey,
    required String blake3,
    required String ofItem,
    required String ofCreateKey,
  }) => _tx(() async {
    final row = await _itemOrNull(itemId);
    if (row == null || _ended(await batch(row.batchId))) {
      return PlanWrite.stale;
    }
    if (row.createKey != ifCreateKey) return PlanWrite.stale;
    if (!_undecidedStates.contains(row.state)) return PlanWrite.alreadyDecided;
    if (row.blake3 != blake3) return PlanWrite.stale;
    final twin = await (_db.select(
      _db.importItems,
    )..where((i) => i.id.equals(ofItem) & _ownItem(i))).getSingleOrNull();
    if (twin == null ||
        twin.id == itemId ||
        twin.batchId != row.batchId ||
        twin.createKey != ofCreateKey ||
        twin.blake3 != blake3 ||
        twin.state == 'skipped') {
      return PlanWrite.stale;
    }
    await _update(
      itemId,
      const ImportItemsCompanion(
        state: Value('skipped'),
        reason: Value('duplicate'),
      ),
    );
    return PlanWrite.applied;
  });

  static const _undecidedStates = ['staged', 'hashing'];

  /// Records that the library holds [itemId]'s bytes as [assetId]: `done`, or
  /// `adding_to_album` when the batch has an album *now*. The album is read in
  /// the same transaction as the write, so a change of album while the lookup
  /// was in flight is honoured, never decided against a stale choice.
  Future<PlanWrite> decideInLibrary(
    String itemId, {
    required String ifCreateKey,
    required String assetId,
  }) => _tx(() async {
    final row = await _itemOrNull(itemId);
    final batch = row == null ? null : await this.batch(row.batchId);
    if (row == null || _ended(batch)) return PlanWrite.stale;
    if (row.createKey != ifCreateKey) return PlanWrite.stale;
    if (!const ['staged', 'hashing'].contains(row.state)) {
      return PlanWrite.alreadyDecided;
    }
    await _update(
      itemId,
      ImportItemsCompanion(
        // A clip is not an album entry of its own (D9): it is never album work.
        state: Value(
          batch!.albumId == null || row.part == 'motion'
              ? 'done'
              : 'adding_to_album',
        ),
        reason: const Value('in_library'),
        assetId: Value(assetId),
      ),
    );
    return PlanWrite.applied;
  });

  Future<PlanWrite> _moveItem(
    String itemId, {
    required String ifCreateKey,
    required List<String> from,
    required String to,
    String? reason,
  }) => _tx(() async {
    final row = await _itemOrNull(itemId);
    if (row == null || _ended(await batch(row.batchId))) {
      return PlanWrite.stale;
    }
    if (row.createKey != ifCreateKey) return PlanWrite.stale;
    if (!from.contains(row.state)) return PlanWrite.alreadyDecided;
    await _update(
      itemId,
      ImportItemsCompanion(state: Value(to), reason: Value(reason)),
    );
    return PlanWrite.applied;
  });

  /// The identity of [itemId] as a step starts, for the guards of its writes.
  Future<StepIdentity> identity(String itemId) => _tx(() async {
    final row = await _requireItem(itemId);
    return StepIdentity.of(row, await batch(row.batchId));
  });

  static bool _sameItem(
    ImportItemRow row,
    ImportBatchRow? batch,
    StepIdentity identity,
  ) =>
      row.createKey == identity.createKey &&
      row.createKeyRename == identity.renameKey &&
      row.blake3 == identity.blake3 &&
      batch?.landingFolder == identity.folder;

  /// Claims a request of the step the item is in ([from]), in one transaction
  /// with the checks it needs: the item is still the one the step began with
  /// ([identity]), is in [from], its batch is not held, nothing it waits for is
  /// still due (the retry time, a sign-in), and, for a create ([body] given),
  /// the landing folder is the one recorded, verified, and the one the keys
  /// were claimed for. Only then does a claim say [SendClaimKind.go], and for a
  /// create it records the folder the body is addressed to and draws the rename
  /// key when the body needs one. Every request of a step, follow-ups included,
  /// is claimed again. With [peek] it only says whether the request would go
  /// and writes nothing.
  ///
  /// A create is claimed for the name the step planned with ([expectName]): when
  /// the stored name differs (another run committed a new group suffix after the
  /// step read the item) the plan is stale and nothing is sent.
  Future<SendClaim> claimStep(
    String itemId, {
    required StepIdentity identity,
    required String from,
    required DateTime now,
    CreateBody? body,
    String? expectName,
    bool peek = false,
  }) => _tx(() async {
    final row = await _itemOrNull(itemId);
    if (row == null) return const SendClaim._(SendClaimKind.stale);
    final owner = await batch(row.batchId);
    if (_ended(owner) ||
        !_sameItem(row, owner, identity) ||
        (body != null && expectName != null && row.displayName != expectName)) {
      return const SendClaim._(SendClaimKind.stale);
    }
    if (row.state != from) return const SendClaim._(SendClaimKind.notDue);
    if (owner!.state == 'held') {
      return SendClaim._(SendClaimKind.blocked, reason: owner.reason);
    }
    final gate = _sendBlock(owner);
    if (gate != null) return SendClaim._(SendClaimKind.waiting, reason: gate);
    if (body != null) {
      final recorded = await landingFolder(owner.householdId);
      if (identity.folder == null ||
          recorded?.folderId != identity.folder ||
          recorded?.verifiedAt == null) {
        return const SendClaim._(
          SendClaimKind.blocked,
          reason: 'folder_unverified',
        );
      }
    }
    if (row.reason == signInWait) {
      return const SendClaim._(SendClaimKind.waiting, reason: signInWait);
    }
    final due = row.nextAttemptAt;
    if (due != null && now.toUtc().millisecondsSinceEpoch < due) {
      return SendClaim._(
        SendClaimKind.waiting,
        reason: row.reason,
        retryAt: DateTime.fromMillisecondsSinceEpoch(due, isUtc: true),
      );
    }
    if (body == null) return const SendClaim._(SendClaimKind.go);
    if (row.groupId != null) {
      final siblings =
          await (_db.select(_db.importItems)..where(
                (i) =>
                    i.batchId.equals(row.batchId) &
                    i.groupId.equals(row.groupId!) &
                    i.id.equals(row.id).not() &
                    _ownItem(i),
              ))
              .get();
      // Another part of the group needs a decision about its name: no part is
      // linked under a name that could split the stem until it is made.
      if (siblings.any(
        (p) => p.state == 'held' && p.reason == 'name_conflict',
      )) {
        return const SendClaim._(
          SendClaimKind.waiting,
          reason: 'name_conflict',
        );
      }
      // Link order only: the still's ingestion looks for its clip, so the clip
      // is linked first; a clip that needs the person no longer holds the still
      // back (D9). Uploads are claimed without a body and never wait here.
      if (row.part == 'still') {
        final motion = siblings.where((p) => p.part == 'motion').firstOrNull;
        if (motion != null && _beforeLinked.contains(motion.state)) {
          return const SendClaim._(
            SendClaimKind.waiting,
            reason: 'motion_first',
          );
        }
      }
    }
    final claimed = row.createParent;
    if (claimed != null && claimed != identity.folder) {
      return SendClaim._(SendClaimKind.reconcile, oldParent: claimed);
    }
    // A peek only asks whether a send would go, and writes nothing.
    if (peek) return const SendClaim._(SendClaimKind.go);
    var key = body == CreateBody.fail ? row.createKey : row.createKeyRename;
    if (key == null) {
      key = await _freshKey(const {});
      await _update(itemId, ImportItemsCompanion(createKeyRename: Value(key)));
    }
    if (claimed == null) {
      await _update(
        itemId,
        ImportItemsCompanion(createParent: Value(identity.folder)),
      );
    }
    return SendClaim._(SendClaimKind.go, key: key, name: row.displayName);
  });

  /// The landing folder changed after [oldParent] got a create of [itemId] and
  /// [oldParent] was read back with nothing of the item in it: both create keys
  /// are replaced, so no key is used for another body, and the claim of the
  /// folder is cleared. Returns the identity the step goes on with, or null
  /// when the item is no longer the one the step began with (nothing written).
  Future<StepIdentity?> replaceKeysForParent(
    String itemId, {
    required StepIdentity identity,
    required String oldParent,
  }) => _tx(() async {
    final row = await _itemOrNull(itemId);
    if (row == null) return null;
    final owner = await batch(row.batchId);
    if (_ended(owner) ||
        !_sameItem(row, owner, identity) ||
        row.createParent != oldParent) {
      return null;
    }
    final key = await _freshKey(const {});
    await _update(
      itemId,
      ImportItemsCompanion(
        createKey: Value(key),
        createKeyRename: const Value(null),
        createParent: const Value(null),
        attempts: const Value(0),
        nextAttemptAt: const Value(null),
        keyReplaced: Value(
          'create_key:${CreateKeyReplacement.parentChanged.code}',
        ),
      ),
    );
    return identity.withKeys(key);
  });

  // The states in which an item has not got its Files entry and may still get
  // one without the person.
  static const _beforeLinked = {
    'staged',
    'hashing',
    'waiting_network',
    'uploading',
    'linking',
  };

  /// The reason an item waits for the account to sign in again.
  static const signInWait = 'sign_in_required';

  /// The account signed in again: every step of this account that waited for
  /// it may run, and the count of those is returned.
  Future<int> resumeAfterSignIn() => _tx(
    () => _db.customUpdate(
      'UPDATE import_item SET reason = NULL WHERE reason = ?1 '
      "AND state IN ('linking', 'uploading', 'waiting_asset', "
      "'adding_to_album') AND batch_id IN "
      '(SELECT id FROM import_batch WHERE server = ?2 AND account = ?3 '
      "AND state <> 'cancelled')",
      variables: [
        Variable.withString(signInWait),
        Variable.withString(scope.server),
        Variable.withString(scope.account),
      ],
      updates: {_db.importItems},
    ),
  );

  /// The Files entry for [itemId]'s bytes exists as [fileId] (a created file,
  /// or an existing one that holds the same bytes): `waiting_asset` when the
  /// batch has an album, else `done`. Only from `linking`, and only while the
  /// item is still the one [identity] names.
  Future<PlanWrite> recordLinked(
    String itemId, {
    required StepIdentity identity,
    required String fileId,
  }) => _step(
    itemId,
    identity: identity,
    from: const ['linking'],
    change: (row, batch) => ImportItemsCompanion(
      // A clip is not an album entry of its own: only a single item and the
      // still of a Live Photo wait for their asset.
      state: Value(
        batch?.albumId == null || row.part == 'motion'
            ? 'done'
            : 'waiting_asset',
      ),
      reason: const Value(null),
      fileId: Value(fileId),
      nextAttemptAt: const Value(null),
    ),
  );

  /// The server holds the bytes of [itemId] (the upload finished, or it already
  /// had them): the item goes on to `linking`, and the upload's key and path,
  /// which belong to a finished upload, are forgotten. Only from `uploading`, and only while the item is still the one [identity]
  /// names.
  Future<PlanWrite> recordUploaded(
    String itemId, {
    required StepIdentity identity,
  }) => _step(
    itemId,
    identity: identity,
    from: const ['uploading'],
    change: (row, batch) => const ImportItemsCompanion(
      state: Value('linking'),
      reason: Value(null),
      attempts: Value(0),
      nextAttemptAt: Value(null),
      uploadKey: Value(null),
      uploadPath: Value(null),
    ),
  );

  /// The server holds no claim on the bytes: [itemId] goes back to `uploading`
  /// and the miss is counted. The [maxBlobMisses]th further miss holds the item
  /// (`blob_missing`) instead, so a blob the server keeps losing cannot loop.
  ///
  /// The 404 is a definite answer, nothing was created, and the server replays
  /// the answer it gave to a key: the key of the [body] that got it is replaced,
  /// so the create after the next upload is a new request, and the folder it
  /// was claimed for is let go.
  Future<UploadSend> sendToUpload(
    String itemId, {
    required StepIdentity identity,
    required CreateBody body,
  }) => _tx(() async {
    final row = await _itemOrNull(itemId);
    if (row == null) return UploadSend.stale;
    final owner = await batch(row.batchId);
    if (_ended(owner) ||
        !_sameItem(row, owner, identity) ||
        row.state != 'linking') {
      return UploadSend.stale;
    }
    final held = row.blobMisses >= maxBlobMisses;
    final key = await _freshKey(const {});
    final rename = body == CreateBody.rename;
    await _update(
      itemId,
      ImportItemsCompanion(
        state: Value(held ? 'held' : 'uploading'),
        reason: const Value('blob_missing'),
        blobMisses: Value(row.blobMisses + 1),
        nextAttemptAt: const Value(null),
        createKey: rename ? const Value.absent() : Value(key),
        createKeyRename: rename ? Value(key) : const Value.absent(),
        createParent: const Value(null),
        keyReplaced: Value(
          '${rename ? 'create_key_rename' : 'create_key'}:'
          '${CreateKeyReplacement.notFound.code}',
        ),
      ),
    );
    return held ? UploadSend.held : UploadSend.sent;
  });

  /// Holds the [step] (`linking` or `uploading`) of [itemId] for the person's
  /// decision, naming the [reason]; only while the item is still in that step.
  ///
  /// With [replacing], the key of that create body is replaced in the same write: the server
  /// replays what it answered to a key, so a refusal held for the person must not be asked again
  /// under it.
  Future<PlanWrite> holdStep(
    String itemId, {
    required StepIdentity identity,
    required String step,
    required String reason,
    CreateBody? replacing,
  }) async {
    final fresh = replacing == null ? null : await _freshKey(const {});
    final rename = replacing == CreateBody.rename;
    return _step(
      itemId,
      identity: identity,
      from: [step],
      change: (row, batch) => ImportItemsCompanion(
        state: const Value('held'),
        reason: Value(reason),
        nextAttemptAt: const Value(null),
        createKey: fresh == null || rename
            ? const Value.absent()
            : Value(fresh),
        createKeyRename: fresh == null || !rename
            ? const Value.absent()
            : Value(fresh),
        createParent: fresh == null ? const Value.absent() : const Value(null),
        keyReplaced: fresh == null
            ? const Value.absent()
            : Value(
                '${rename ? 'create_key_rename' : 'create_key'}:'
                '${CreateKeyReplacement.refused.code}',
              ),
      ),
    );
  }

  /// Leaves [itemId] out for [reason] (a file the server will not take); only
  /// while the item is still in [step].
  Future<PlanWrite> skipStep(
    String itemId, {
    required StepIdentity identity,
    required String step,
    required String reason,
  }) => _step(
    itemId,
    identity: identity,
    from: [step],
    change: (row, batch) => ImportItemsCompanion(
      state: const Value('skipped'),
      reason: Value(reason),
      nextAttemptAt: const Value(null),
    ),
  );

  /// Makes [itemId] wait before its [step] is tried again: it keeps its state
  /// (the step to resume), names the [reason], counts the attempt and is due
  /// again at [retryAt]. A wait without a time is the sign-in wait
  /// ([signInWait]); [claimStep] refuses every send of an item that waits.
  Future<PlanWrite> parkStep(
    String itemId, {
    required StepIdentity identity,
    required String step,
    required String reason,
    required DateTime? retryAt,
  }) => _step(
    itemId,
    identity: identity,
    from: [step],
    change: (row, batch) => ImportItemsCompanion(
      reason: Value(reason),
      attempts: Value(row.attempts + _attemptOf(reason)),
      nextAttemptAt: Value(retryAt == null ? null : _ms(retryAt)),
    ),
  );

  /// The reason of an item the server turned away for its pace. It is not a failed attempt of the
  /// item: the limit is the client's, so it must not grow the item's own backoff.
  static const rateLimited = 'rate_limited';

  static int _attemptOf(String reason) => reason == rateLimited ? 0 : 1;

  static const _retryableByKey = ['unconfirmed', 'name_conflict'];

  /// The person asked to try again an item the app could not confirm
  /// (`held`, reason `unconfirmed`): the create key of the body in play is
  /// replaced once, with the reason `userRetry`, the claim of a folder is
  /// dropped (the person accepts the risk of a copy in the old one), and the
  /// item goes back to `linking`. The rename body is in play once its key
  /// exists.
  Future<void> retryUnconfirmed(String itemId) => _tx(() async {
    final row = await _requireLive(itemId);
    // A file that exists is never created again: an album hold (the item has
    // its `file_id`) is not an unconfirmed create.
    if (row.state != 'held' ||
        !_retryableByKey.contains(row.reason) ||
        row.fileId != null ||
        row.assetId != null) {
      throw const ImportItemNotHeld();
    }
    await replaceCreateKey(
      itemId,
      body: row.createKeyRename == null ? CreateBody.fail : CreateBody.rename,
      reason: CreateKeyReplacement.userRetry,
    );
    await _update(
      itemId,
      const ImportItemsCompanion(
        state: Value('linking'),
        reason: Value(null),
        attempts: Value(0),
        nextAttemptAt: Value(null),
        createParent: Value(null),
      ),
    );
  });

  // A write for one step of an item: only while the item is still the one
  // [identity] names (same keys, bytes and landing folder: not restaged, not
  // re-keyed, not re-homed) and is in one of the [from] states.
  Future<PlanWrite> _step(
    String itemId, {
    required StepIdentity identity,
    required List<String> from,
    required ImportItemsCompanion Function(
      ImportItemRow row,
      ImportBatchRow? batch,
    )
    change,
  }) => _tx(() async {
    final row = await _itemOrNull(itemId);
    if (row == null) return PlanWrite.stale;
    final owner = await batch(row.batchId);
    if (_ended(owner) || !_sameItem(row, owner, identity)) {
      return PlanWrite.stale;
    }
    if (!from.contains(row.state)) return PlanWrite.alreadyDecided;
    await _update(itemId, change(row, owner));
    return PlanWrite.applied;
  });

  /// Takes [itemId] back to a staged copy of [size] bytes that is not hashed.
  ///
  /// In one transaction it drops everything that came from the old bytes: hash,
  /// upload key and path, rename key, file and asset ids, album flag and
  /// attempts, and draws new create and add keys. No key of the old bytes
  /// survives next to the new ones.
  ///
  /// The bytes the item held may have been the only reason other items of the
  /// batch were left out as their twins. In the same transaction, when no other
  /// item of the batch still holds those bytes unskipped, every such twin goes
  /// back to `staged` with its hash kept, and the next plan elects a new
  /// representative.
  Future<void> restage(String itemId, {required int size}) => _tx(() async {
    final old = await _requireLive(itemId);
    final createKey = await _freshKey(const {});
    final addKey = await _freshKey({createKey});
    await _update(
      itemId,
      ImportItemsCompanion(
        size: Value(size),
        blake3: const Value(null),
        state: const Value('staged'),
        reason: const Value(null),
        uploadKey: const Value(null),
        uploadPath: const Value(null),
        createKey: Value(createKey),
        createKeyRename: const Value(null),
        createParent: const Value(null),
        blobMisses: const Value(0),
        addKey: Value(addKey),
        fileId: const Value(null),
        assetId: const Value(null),
        assetWaitSince: const Value(null),
        albumAdded: const Value(false),
        attempts: const Value(0),
        nextAttemptAt: const Value(null),
        keyReplaced: const Value('restaged'),
      ),
    );
    final oldHash = old.blake3;
    if (oldHash != null) {
      await _reopenTwins(old.batchId, oldHash, except: itemId);
    }
  });

  // Twins left out because of [hash] go back to staged unless another item
  // other than [except] still holds those bytes without being skipped.
  Future<void> _reopenTwins(
    String batchId,
    String hash, {
    required String except,
  }) async {
    final holders =
        await (_db.select(_db.importItems)..where(
              (i) =>
                  i.batchId.equals(batchId) &
                  i.blake3.equals(hash) &
                  i.id.equals(except).not() &
                  _ownItem(i),
            ))
            .get();
    if (holders.any((i) => i.state != 'skipped')) return;
    await (_db.update(_db.importItems)..where(
          (i) =>
              i.batchId.equals(batchId) &
              i.blake3.equals(hash) &
              i.state.equals('skipped') &
              i.reason.equals('duplicate') &
              _ownItem(i),
        ))
        .write(
          const ImportItemsCompanion(
            state: Value('staged'),
            reason: Value(null),
          ),
        );
  }

  /// Gives [itemId] a new key for the album add, for a changed destination (a
  /// new album). Nothing else of the row changes. Returns the new key.
  Future<String> replaceAddKey(String itemId) => _tx(() async {
    await _requireLive(itemId);
    return _replaceAddKey(itemId);
  });

  Future<String> _replaceAddKey(String itemId) async {
    final key = await _freshKey(const {});
    await _update(
      itemId,
      ImportItemsCompanion(
        addKey: Value(key),
        keyReplaced: const Value('add_key:album_changed'),
      ),
    );
    return key;
  }

  /// Moves [batchId] to another album (or to none, with a null [albumId]).
  ///
  /// In one transaction it records the album and drops the acknowledgement of
  /// the old one, and gives every item that has not joined the old album a new
  /// add key: the old key belongs to the old album's request body. The album
  /// cannot change without the keys, nor the keys without the album. The same
  /// album again changes nothing. Items already added stay where they are.
  Future<void> changeAlbum(
    String batchId, {
    required String? albumId,
    String? albumRole,
  }) => _tx(() async {
    final batch =
        await this.batch(batchId) ?? (throw const ImportUnknownBatch());
    if (_ended(batch)) throw const ImportBatchCancelled();
    if (batch.albumId == albumId) return;
    await (_db.update(
      _db.importBatches,
    )..where((b) => b.id.equals(batchId))).write(
      ImportBatchesCompanion(
        albumId: Value(albumId),
        albumRole: Value(albumRole),
        albumAck: const Value(null),
      ),
    );
    for (final item in await items(batchId)) {
      if (!item.albumAdded) await _replaceAddKey(item.id);
    }
  });

  /// Gives [itemId] a new key for the create request of [body], after the
  /// authorised recovery [reason]. A retry never calls this: the same body
  /// keeps its key. Nothing else of the row changes. Returns the new key.
  Future<String> replaceCreateKey(
    String itemId, {
    required CreateBody body,
    required CreateKeyReplacement reason,
  }) => _tx(() async {
    await _requireLive(itemId);
    final key = await _freshKey(const {});
    final rename = body == CreateBody.rename;
    await _update(
      itemId,
      ImportItemsCompanion(
        createKey: rename ? const Value.absent() : Value(key),
        createKeyRename: rename ? Value(key) : const Value.absent(),
        keyReplaced: Value(
          '${rename ? 'create_key_rename' : 'create_key'}:${reason.code}',
        ),
      ),
    );
    return key;
  });

  /// The item whose current create key is [createKey], or null: no such item
  /// in this account, or it was restaged since the key was taken.
  Future<ImportItemRow?> itemByCreateKey(String createKey) => _read(
    () =>
        (_db.select(_db.importItems)
              ..where((i) => i.createKey.equals(createKey) & _ownItem(i)))
            .getSingleOrNull(),
  );

  /// The resumable upload's saved key and path for the item that has
  /// [createKey], or null when that item is gone (restaged) or has none.
  ///
  /// The upload state is addressed by the item's create key, not its id: a
  /// restage draws a new create key and drops the state, so a call that began
  /// before it finds nothing, and writes nothing, on the replacement.
  Future<({String key, String? path, String blake3, int size})?> uploadStateFor(
    String createKey,
  ) async {
    final row = await itemByCreateKey(createKey);
    final blake3 = row?.blake3;
    final key = row?.uploadKey;
    if (row == null || blake3 == null || key == null) return null;
    return (key: key, path: row.uploadPath, blake3: blake3, size: row.size);
  }

  /// Saves the uploader's [key] (and [path] once known) for the item that has
  /// [createKey], in one transaction with that check. Refused
  /// ([ImportUploadStateMismatch]) when no item has it any more, for other
  /// content than the item's hash, and for a key another request uses.
  Future<void> saveUploadState(
    String createKey, {
    required String blake3,
    required int size,
    required String key,
    String? path,
  }) => _tx(() async {
    final row =
        await (_db.select(_db.importItems)
              ..where((i) => i.createKey.equals(createKey) & _ownItem(i)))
            .getSingleOrNull();
    if (row == null ||
        _ended(await batch(row.batchId)) ||
        row.blake3 != blake3 ||
        row.size != size) {
      throw const ImportUploadStateMismatch();
    }
    if (key != row.uploadKey && await _keyInUse(key)) {
      throw const ImportKeyReused();
    }
    await _update(
      row.id,
      ImportItemsCompanion(uploadKey: Value(key), uploadPath: Value(path)),
    );
  });

  /// Forgets the upload key and path of the item that has [createKey]. Nothing
  /// happens when no item has it any more: a late clear for a restaged item
  /// cannot reach the replacement.
  Future<void> clearUploadState(String createKey) => _tx(() async {
    final row =
        await (_db.select(_db.importItems)
              ..where((i) => i.createKey.equals(createKey) & _ownItem(i)))
            .getSingleOrNull();
    if (row == null || _ended(await batch(row.batchId))) return;
    await _update(
      row.id,
      const ImportItemsCompanion(
        uploadKey: Value(null),
        uploadPath: Value(null),
      ),
    );
  });

  /// Records [folderId] as [owner]'s landing folder in [householdId], replacing
  /// the one recorded before; refuses another server or account.
  Future<void> recordLandingFolder({
    required AccountScope owner,
    required String householdId,
    required String folderId,
    required String name,
    required DateTime now,
  }) async {
    if (owner != scope) throw const ImportScopeMismatch();
    await _txOwn(() async {
      await _requireOpen();
      await _upsertLandingFolder(
        householdId: householdId,
        folderId: folderId,
        name: name,
        now: now,
      );
    });
  }

  Future<void> _upsertLandingFolder({
    required String householdId,
    required String folderId,
    required String name,
    required DateTime now,
  }) {
    final row = LandingFoldersCompanion.insert(
      server: scope.server,
      account: scope.account,
      householdId: householdId,
      folderId: folderId,
      name: name,
      createdAt: _ms(now),
    );
    return _db
        .into(_db.landingFolders)
        .insert(
          row,
          onConflict: DoUpdate(
            (_) => LandingFoldersCompanion(
              folderId: row.folderId,
              name: row.name,
              createdAt: row.createdAt,
              verifiedAt: const Value(null),
              // A new folder is a new audience: what was seen and acknowledged for the old
              // one says nothing about it.
              audienceSeen: const Value(null),
              audienceAck: const Value(null),
              audienceAckAt: const Value(null),
            ),
            target: [
              _db.landingFolders.server,
              _db.landingFolders.account,
              _db.landingFolders.householdId,
            ],
          ),
        );
  }

  /// Records [folderId], which a run of batch [batchId] has just created, as
  /// its household's landing folder, only while nothing it was made under has
  /// changed. In ONE transaction it reads again the batch (it exists in this
  /// account, is not cancelled), the conditions as they are now (the gate: the
  /// session is the batch's account and household, the network allows it) and
  /// the landing folder recorded for the household, which must still be
  /// [expectedPrior] (null: none). Returns null when it recorded the folder, or
  /// why it did not: `batch_unknown`, `cancelled`, a send block of the gate, or
  /// `superseded` when another folder was recorded meanwhile (it is never
  /// overwritten by this late answer). A refusal writes nothing at all.
  Future<String?> recordCreatedLandingFolder(
    String batchId, {
    required String? expectedPrior,
    required String folderId,
    required String name,
    required DateTime now,
  }) => _txOwn(() async {
    // Nothing is recorded while the account signs out, through any handle.
    if (await _fenced()) return 'signing_out';
    final owner = await batch(batchId);
    if (owner == null) return 'batch_unknown';
    if (_ended(owner)) return 'cancelled';
    final block = _sendBlock(owner);
    if (block != null) return block;
    final recorded = await landingFolder(owner.householdId);
    if (recorded?.folderId != expectedPrior) return 'superseded';
    await _upsertLandingFolder(
      householdId: owner.householdId,
      folderId: folderId,
      name: name,
      now: now,
    );
    return null;
  });

  /// Holds [batchId] for the person's decision with the named [reason]. The
  /// time it first needed attention is kept across repeated holds.
  Future<bool> holdBatch(
    String batchId, {
    required String reason,
    required DateTime now,
  }) => _tx(() async {
    final batch =
        await this.batch(batchId) ?? (throw const ImportUnknownBatch());
    return _hold(batch, reason: reason, now: now);
  });

  Future<bool> _hold(
    ImportBatchRow batch, {
    required String reason,
    required DateTime now,
  }) async {
    if (_holdsForAnotherReason(batch)) return false;
    await (_db.update(
      _db.importBatches,
    )..where((b) => b.id.equals(batch.id))).write(
      ImportBatchesCompanion(
        state: const Value('held'),
        reason: Value(reason),
        attentionSince: Value(batch.attentionSince ?? _ms(now)),
      ),
    );
    return true;
  }

  /// Holds [batchId] because the check of [checkedFolder] failed with
  /// [reason], only if [checkedFolder] is still the landing folder recorded for
  /// the batch's household (null: none was recorded when the check began, and
  /// none is now). A check that finished after the folder was replaced says
  /// nothing about the replacement, so it writes nothing, exactly as a late
  /// success is refused by [useLandingFolder]. A hold for another reason is
  /// never replaced either. With [onlyFor] the hold is written only while that
  /// item is still the one, in the step, that asked for the check: a check an
  /// item began and that finished after the item was replaced says nothing about
  /// the replacement. With [audienceSeen] (the hash of what a `folder_shared`
  /// check found) it is recorded on the folder in the same write, which is what
  /// "Import anyway" may acknowledge. Returns whether the hold was written.
  Future<bool> holdForLandingFolder(
    String batchId, {
    required String? checkedFolder,
    required String reason,
    required DateTime now,
    ItemGuard? onlyFor,
    String? audienceSeen,
  }) => _tx(() async {
    // Only the holds the check itself puts on a batch: any other reason would be one that no
    // check may read past.
    if (!landingFolderHolds.contains(reason)) {
      throw StateError('not a landing folder hold: $reason');
    }
    final batch =
        await this.batch(batchId) ?? (throw const ImportUnknownBatch());
    final recorded = await landingFolder(batch.householdId);
    if (recorded?.folderId != checkedFolder) return false;
    if (onlyFor != null) {
      final row = await _requireItem(onlyFor.itemId);
      if (row.batchId != batchId ||
          !_sameItem(row, batch, onlyFor.identity) ||
          row.state != onlyFor.state) {
        return false;
      }
    }
    final held = await _hold(batch, reason: reason, now: now);
    if (held && audienceSeen != null && checkedFolder != null) {
      await _writeFolder(
        batch.householdId,
        checkedFolder,
        LandingFoldersCompanion(audienceSeen: Value(audienceSeen)),
      );
    }
    return held;
  });

  Future<int> _writeFolder(
    String householdId,
    String folderId,
    LandingFoldersCompanion values,
  ) =>
      (_db.update(_db.landingFolders)..where(
            (f) =>
                f.server.equals(scope.server) &
                f.account.equals(scope.account) &
                f.householdId.equals(householdId) &
                f.folderId.equals(folderId),
          ))
          .write(values);

  /// Points [batchId] at its checked landing folder and stamps the recorded
  /// folder as verified at [verifiedAt]. A hold the folder check put on the
  /// batch (`folder_shared`, `folder_unknown`, `access`) is lifted.
  ///
  /// Returns false and changes nothing when the batch carries a hold for any
  /// other reason, or when [folderId] is not the folder now recorded for the
  /// batch's household: a check that finished after the folder was replaced
  /// says nothing about the replacement.
  ///
  /// With [acknowledge] (the hash of what the check found shared just now) the
  /// person's "Import anyway" is recorded in the same write, and only while that
  /// is exactly what the last hold showed ([LandingFolderRow.audienceSeen]);
  /// anything else changes nothing and returns false, so the person is asked
  /// again about what is there now.
  Future<bool> useLandingFolder(
    String batchId, {
    required String folderId,
    required DateTime verifiedAt,
    String? acknowledge,
  }) => _tx(() async {
    final batch =
        await this.batch(batchId) ?? (throw const ImportUnknownBatch());
    if (_holdsForAnotherReason(batch)) return false;
    if (acknowledge != null) {
      final recorded = await landingFolder(batch.householdId);
      if (recorded?.folderId != folderId ||
          recorded?.audienceSeen != acknowledge) {
        return false;
      }
    }
    final stamped = await _writeFolder(
      batch.householdId,
      folderId,
      LandingFoldersCompanion(
        verifiedAt: Value(_ms(verifiedAt)),
        audienceAck: acknowledge == null
            ? const Value.absent()
            : Value(acknowledge),
        audienceAckAt: acknowledge == null
            ? const Value.absent()
            : Value(_ms(verifiedAt)),
      ),
    );
    if (stamped == 0) return false;
    final release = batch.state == 'held';
    if (release) {
      // The share goes on: its files' week starts now, not at the confirmation they waited out.
      await (_db.update(_db.importItems)
            ..where((i) => i.batchId.equals(batchId)))
          .write(ImportItemsCompanion(retriedAt: Value(_ms(verifiedAt))));
    }
    await (_db.update(
      _db.importBatches,
    )..where((b) => b.id.equals(batchId))).write(
      ImportBatchesCompanion(
        landingFolder: Value(folderId),
        state: release ? const Value('staged') : const Value.absent(),
        reason: release ? const Value(null) : const Value.absent(),
        attentionSince: release ? const Value(null) : const Value.absent(),
      ),
    );
    return true;
  });

  /// Whether [batch] is held for a reason the landing-folder check did not put
  /// there, or was cancelled: the check must neither replace nor lift it.
  static bool _holdsForAnotherReason(ImportBatchRow batch) =>
      batch.state == 'cancelled' ||
      (batch.state == 'held' && !landingFolderHolds.contains(batch.reason));

  /// The reasons the landing-folder check holds a batch for.
  static const landingFolderHolds = {
    'folder_shared',
    'folder_unknown',
    'access',
  };

  /// The landing folder of this account in [householdId], or null.
  Future<LandingFolderRow?> landingFolder(String householdId) => _read(
    () =>
        (_db.select(_db.landingFolders)..where(
              (f) =>
                  f.server.equals(scope.server) &
                  f.account.equals(scope.account) &
                  f.householdId.equals(householdId),
            ))
            .getSingleOrNull(),
  );

  /// Why an item is held at the album step for a reason only an
  /// acknowledgement of the audience can lift.
  static const audienceReasons = ['audience_unconfirmed', 'audience_changed'];

  /// Why an item is held at the album step because of the album itself.
  static const albumReasons = [
    'album_changed',
    'album_refused',
    'album_full',
    ...audienceReasons,
  ];

  /// The person acknowledged the audience of the batch's album as the list
  /// showed it ([albumId], [role], [shared]). It records that and nothing else,
  /// and lifts only the holds that asked for it: an item held because the
  /// album is gone, unwritable or changed stays held, since the live check
  /// runs again before every add. Returns how many items it released.
  Future<int> acknowledgeAudience(
    String batchId, {
    required String albumId,
    required String role,
    required bool shared,
    required DateTime now,
  }) => _tx(() async {
    final owner = await batch(batchId) ?? (throw const ImportUnknownBatch());
    if (_ended(owner)) throw const ImportBatchCancelled();
    await (_db.update(
      _db.importBatches,
    )..where((b) => b.id.equals(batchId) & _ownBatch(b))).write(
      ImportBatchesCompanion(
        albumAck: Value(
          AudienceAck(
            albumId: albumId,
            role: role,
            shared: shared,
            at: now,
          ).encode(),
        ),
      ),
    );
    return _releaseHeld(batchId, audienceReasons);
  });

  /// "Choose another album": [changeAlbum] for [albumId] and [role], and every
  /// item the album step held for the old album (refused, full, changed, or
  /// waiting for an acknowledgement) now waits for the acknowledgement of the
  /// new one. Nothing is added until it is given; nothing is uploaded or linked
  /// again, since the items keep their file and asset.
  Future<void> chooseAlbum(
    String batchId, {
    required String albumId,
    required String role,
  }) => _tx(() async {
    final before = await batch(batchId);
    await changeAlbum(batchId, albumId: albumId, albumRole: role);
    if (before?.albumId == albumId) return;
    for (final item in await items(batchId)) {
      if (_inAlbumStep(item) &&
          item.state == 'held' &&
          albumReasons.contains(item.reason)) {
        await _update(
          item.id,
          const ImportItemsCompanion(reason: Value('audience_unconfirmed')),
        );
      }
    }
  });

  /// "Skip the album": the batch has no album from now on, and every item that had
  /// reached the album step without joining it ends `done` with the reason
  /// `not_added_to_album`, keeping its library file and asset. Items already in the
  /// album stay there and keep their key. Files still on their way (not yet at the
  /// album step) go on and end in the library alone. It is [changeAlbum] to none
  /// plus the end of the step, in one transaction. Returns how many items it ended.
  Future<int> skipAlbum(String batchId) => _tx(() async {
    final owner = await batch(batchId) ?? (throw const ImportUnknownBatch());
    if (_ended(owner)) throw const ImportBatchCancelled();
    await changeAlbum(batchId, albumId: null);
    var ended = 0;
    for (final item in await items(batchId)) {
      if (item.albumAdded ||
          !_inAlbumStep(item) ||
          !(_albumStates.contains(item.state) ||
              (item.state == 'held' && albumReasons.contains(item.reason)))) {
        continue;
      }
      await _update(
        item.id,
        const ImportItemsCompanion(
          state: Value('done'),
          reason: Value('not_added_to_album'),
          nextAttemptAt: Value(null),
        ),
      );
      ended++;
    }
    return ended;
  });

  // Whether the item reached the album step: it has its Files entry, or (an
  // item the library already held) only its asset.
  static bool _inAlbumStep(ImportItemRow item) =>
      item.fileId != null || item.assetId != null;

  Future<int> _releaseHeld(String batchId, List<String> reasons) async {
    var released = 0;
    for (final item in await items(batchId)) {
      if (item.state != 'held' ||
          !_inAlbumStep(item) ||
          !reasons.contains(item.reason)) {
        continue;
      }
      await _update(
        item.id,
        ImportItemsCompanion(
          state: Value(
            item.assetId == null ? 'waiting_asset' : 'adding_to_album',
          ),
          reason: const Value(null),
          attempts: const Value(0),
          nextAttemptAt: const Value(null),
        ),
      );
      released++;
    }
    return released;
  }

  static const _albumStates = ['waiting_asset', 'adding_to_album'];

  /// The reason of an item whose asset did not appear within the foreground
  /// wait: only [AlbumAdder.step] with `wake` looks again.
  static const assetParked = 'asset_parked';

  /// Claims a request of the album step of [itemId] (`waiting_asset` or
  /// `adding_to_album`), in one transaction: the item is still the one the step
  /// began with ([identity]), its batch is not held and still names the album,
  /// and nothing it waits for is due. The first claim of a `waiting_asset` item
  /// records [now] as the start of the wait for its asset. Every request of the
  /// step, follow-ups included, is claimed again.
  ///
  /// An item that is parked for its asset ([assetParked]) has no time it is
  /// due: it waits until the engine [wake]s it (the app opened, a background
  /// run), never because a foreground loop came by again.
  Future<AlbumClaim> claimAlbumStep(
    String itemId, {
    required AlbumIdentity identity,
    required DateTime now,
    bool wake = false,
  }) => _tx(epoch: identity.epoch, () async {
    final row = await _itemOrNull(itemId);
    if (row == null) return const AlbumClaim._(SendClaimKind.stale);
    final owner = await batch(row.batchId);
    final current = AlbumIdentity.of(row, owner);
    if (_ended(owner) ||
        current.addKey != identity.addKey ||
        current.albumId != identity.albumId ||
        current.createKey != identity.createKey ||
        identity.albumId == null) {
      return const AlbumClaim._(SendClaimKind.stale);
    }
    if (!_albumStates.contains(row.state)) {
      return const AlbumClaim._(SendClaimKind.notDue);
    }
    if (owner!.state == 'held') {
      return AlbumClaim._(SendClaimKind.blocked, reason: owner.reason);
    }
    final gate = _sendBlock(owner);
    if (gate != null) return AlbumClaim._(SendClaimKind.waiting, reason: gate);
    if (row.reason == signInWait) {
      return const AlbumClaim._(SendClaimKind.waiting, reason: signInWait);
    }
    if (row.reason == assetParked && !wake) {
      return const AlbumClaim._(SendClaimKind.waiting, reason: assetParked);
    }
    final nowMs = _ms(now);
    final due = row.nextAttemptAt;
    if (due != null && nowMs < due) {
      return AlbumClaim._(
        SendClaimKind.waiting,
        reason: row.reason,
        retryAt: DateTime.fromMillisecondsSinceEpoch(due, isUtc: true),
      );
    }
    var since = row.assetWaitSince;
    if (since == null && row.state == 'waiting_asset') {
      since = nowMs;
      await _update(itemId, ImportItemsCompanion(assetWaitSince: Value(since)));
    }
    return AlbumClaim._(
      SendClaimKind.go,
      item: await _requireItem(itemId),
      waitingSince: since == null
          ? null
          : DateTime.fromMillisecondsSinceEpoch(since, isUtc: true),
    );
  });

  /// The person's library check found the asset of [itemId], a file that is `done` and has none
  /// recorded: it is recorded, nothing else changes. Returns whether it was written.
  Future<bool> recordFoundInLibrary(String itemId, String assetId) =>
      _tx(() async {
        final row = await _itemOrNull(itemId);
        if (row == null ||
            row.state != 'done' ||
            row.assetId != null ||
            _ended(await batch(row.batchId))) {
          return false;
        }
        await _update(itemId, ImportItemsCompanion(assetId: Value(assetId)));
        return true;
      });

  /// The asset of [itemId] exists: it is `adding_to_album` with [assetId].
  Future<PlanWrite> recordAsset(
    String itemId, {
    required AlbumIdentity identity,
    required AlbumSnapshot at,
    required String assetId,
  }) => _albumStep(
    itemId,
    identity: identity,
    at: at,
    from: const ['waiting_asset'],
    change: (row) => ImportItemsCompanion(
      state: const Value('adding_to_album'),
      reason: const Value(null),
      assetId: Value(assetId),
      attempts: const Value(0),
      nextAttemptAt: const Value(null),
    ),
  );

  /// Makes the album step of [itemId] wait: it keeps its state, names the
  /// [reason], counts the attempt and is due again at [retryAt] (never, for
  /// the sign-in wait and for a parked item, until something runs it again).
  Future<PlanWrite> parkAlbumStep(
    String itemId, {
    required AlbumIdentity identity,
    required AlbumSnapshot at,
    required String reason,
    required DateTime? retryAt,
  }) => _albumStep(
    itemId,
    identity: identity,
    at: at,
    from: _albumStates,
    change: (row) => ImportItemsCompanion(
      reason: Value(reason),
      attempts: Value(row.attempts + _attemptOf(reason)),
      nextAttemptAt: Value(retryAt == null ? null : _ms(retryAt)),
    ),
  );

  /// The server holds [itemId] in the album (it added it, or it was there).
  Future<PlanWrite> recordAlbumAdded(
    String itemId, {
    required AlbumIdentity identity,
    required AlbumSnapshot at,
  }) => _albumStep(
    itemId,
    identity: identity,
    at: at,
    from: const ['adding_to_album'],
    change: (row) => const ImportItemsCompanion(
      state: Value('done'),
      reason: Value(null),
      albumAdded: Value(true),
      nextAttemptAt: Value(null),
    ),
  );

  /// The claim that decides to send the add, in one transaction, right before
  /// the request: it is [claimAlbumStep] and, on top of it, the item is still
  /// `adding_to_album` for [assetId] and shows what the step saw ([at]), and
  /// the batch still shows exactly the [consent] the verdict was made for, with
  /// an acknowledgement for this album and role that is dated plausibly. Any
  /// difference answers `stale`: nothing is sent for a consent that changed
  /// while the list was read.
  Future<AlbumClaim> claimAlbumAdd(
    String itemId, {
    required AlbumIdentity identity,
    required AlbumConsent consent,
    required AlbumSnapshot at,
    required String assetId,
    required DateTime now,
  }) => _tx(epoch: identity.epoch, () async {
    final claim = await claimAlbumStep(itemId, identity: identity, now: now);
    if (claim.kind != SendClaimKind.go) return claim;
    final row = claim.item!;
    final owner = await batch(row.batchId);
    final ack = AudienceAck.parse(owner?.albumAck);
    if (owner == null ||
        AlbumConsent.of(owner) != consent ||
        row.state != 'adding_to_album' ||
        row.assetId != assetId ||
        !at.matches(row) ||
        ack == null ||
        ack.albumId != owner.albumId ||
        ack.role != owner.albumRole ||
        !ack.plausible(
          now,
          DateTime.fromMillisecondsSinceEpoch(owner.createdAt, isUtc: true),
        )) {
      return const AlbumClaim._(SendClaimKind.stale);
    }
    return claim;
  });

  /// Ends the album step of [itemId] without an add, keeping the library file
  /// (`file_id` and `asset_id` stay): `held` for the person's decision, or
  /// `done` when nothing more can be tried. [reason] names why.
  Future<PlanWrite> endAlbumStep(
    String itemId, {
    required AlbumIdentity identity,
    required AlbumSnapshot at,
    required String state,
    required String reason,
  }) => _albumStep(
    itemId,
    identity: identity,
    at: at,
    from: _albumStates,
    change: (row) => ImportItemsCompanion(
      state: Value(state),
      reason: Value(reason),
      nextAttemptAt: const Value(null),
    ),
  );

  // A write of the album step is applied only for the item the step began
  // with ([identity]), while it is still in a state of [from], still shows what
  // the step claimed ([at]: an answer that arrives after a newer run moved the
  // item or set a wait changes nothing) and its batch is not held (a hold that
  // arrived during a request is not overwritten).
  Future<PlanWrite> _albumStep(
    String itemId, {
    required AlbumIdentity identity,
    required AlbumSnapshot at,
    required List<String> from,
    required ImportItemsCompanion Function(ImportItemRow row) change,
  }) => _tx(epoch: identity.epoch, () async {
    final row = await _itemOrNull(itemId);
    if (row == null) return PlanWrite.stale;
    final owner = await batch(row.batchId);
    final current = AlbumIdentity.of(row, owner);
    if (_ended(owner) ||
        current.addKey != identity.addKey ||
        current.albumId != identity.albumId ||
        current.createKey != identity.createKey) {
      return PlanWrite.stale;
    }
    if (!from.contains(row.state) || !at.matches(row)) {
      return PlanWrite.alreadyDecided;
    }
    if (owner!.state == 'held') return PlanWrite.alreadyDecided;
    await _update(itemId, change(row));
    return PlanWrite.applied;
  });

  /// Closes the database.
  Future<void> close() => _db.close();

  static final RegExp _hex64 = RegExp(r'^[0-9a-f]{64}$');

  static int _ms(DateTime time) => time.toUtc().millisecondsSinceEpoch;

  static String _randomKey() {
    final random = Random.secure();
    return [
      for (var i = 0; i < 16; i++)
        random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ].join();
  }

  // Every read and write of a row goes through these: a row counts only when
  // its batch belongs to this queue's scope.
  Expression<bool> _ownBatch($ImportBatchesTable b) =>
      b.server.equals(scope.server) & b.account.equals(scope.account);

  Expression<bool> _ownItem($ImportItemsTable i) => i.batchId.isInQuery(
    _db.selectOnly(_db.importBatches)
      ..addColumns([_db.importBatches.id])
      ..where(_ownBatch(_db.importBatches)),
  );

  Future<void> _update(String id, ImportItemsCompanion values) => (_db.update(
    _db.importItems,
  )..where((i) => i.id.equals(id) & _ownItem(i))).write(values);

  Future<ImportItemRow?> _itemOrNull(String id) => (_db.select(
    _db.importItems,
  )..where((i) => i.id.equals(id) & _ownItem(i))).getSingleOrNull();

  // The item, for a write that has no answer for a stale caller: unknown when
  // it is gone, cancelled when its batch was cancelled.
  Future<ImportItemRow> _requireLive(String id) async {
    final row = await _requireItem(id);
    if (_ended(await batch(row.batchId))) throw const ImportBatchCancelled();
    return row;
  }

  Future<ImportItemRow> _requireItem(String id) async =>
      await (_db.select(
        _db.importItems,
      )..where((i) => i.id.equals(id) & _ownItem(i))).getSingleOrNull() ??
      (throw const ImportUnknownItem());

  // A key another request already uses is never drawn again: it would make two
  // request bodies share one idempotency key.
  Future<String> _freshKey(Set<String> alsoTaken) async {
    for (var i = 0; i < _drawLimit; i++) {
      final key = _newKey();
      if (!alsoTaken.contains(key) && !await _keyInUse(key)) return key;
    }
    throw const ImportWriteFailed(causeType: 'KeyExhausted');
  }

  Future<bool> _keyInUse(String key) async =>
      (await _db
              .customSelect(
                'SELECT 1 FROM import_item WHERE ?1 IN '
                '(create_key, create_key_rename, add_key, upload_key) LIMIT 1',
                variables: [Variable.withString(key)],
              )
              .get())
          .isNotEmpty;

  // Every write of the queue is one of these: it reads the scope row first and
  // refuses, before it touches a row, a handle of another generation of the
  // account (a batch or item id may be the new session's by now).
  //
  // [epoch] is the generation the CALLER was bound to (a staging area, a
  // cancellation): the row must be on it too, in this same transaction. The
  // handle's own epoch is not enough for that, because
  // [recoverAfterSignIn] moves it on the same handle, so a call queued before
  // a recovery would run after it under the new epoch.
  Future<T> _tx<T>(Future<T> Function() body, {int? epoch}) => _guard(
    () => _db.transaction(() async {
      await _requireGeneration(epoch);
      return body();
    }),
  );

  // For the writes that check the generation themselves and answer in their
  // own terms: new work (the fence), the teardown (owner and epoch) and the
  // explicit recovery.
  Future<T> _txOwn<T>(Future<T> Function() body) =>
      _guard(() => _db.transaction(body));

  Future<void> _requireGeneration([int? bound]) async {
    final row = await _db
        .customSelect('SELECT epoch FROM import_scope')
        .getSingle();
    final current = row.read<int>('epoch');
    if (current != _epoch || (bound != null && current != bound)) {
      throw const ImportStaleGeneration();
    }
  }

  Future<T> _guard<T>(Future<T> Function() write) =>
      _mapDriverErrors(write, (type) => ImportWriteFailed(causeType: type));

  Future<T> _read<T>(Future<T> Function() read) =>
      _mapDriverErrors(read, (type) => ImportReadFailed(causeType: type));
}

// Whatever the driver throws can carry a statement and its values, so only a
// fixed code and the cause's type leave; the stack trace stays.
Future<T> _mapDriverErrors<T>(
  Future<T> Function() body,
  ImportQueueException Function(String causeType) failure,
) async {
  try {
    return await body();
  } on ImportQueueException {
    rethrow;
  } on Object catch (cause, stack) {
    Error.throwWithStackTrace(failure(cause.runtimeType.toString()), stack);
  }
}
