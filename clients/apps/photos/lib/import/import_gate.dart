import 'dart:async';
import 'dart:io';
import 'dart:math';

import '../sign_out_ledger.dart';
import 'import_owner.dart';
import 'import_queue.dart' show AccountScope;
import 'import_queue_file.dart';
import 'import_sign_out.dart';
import 'import_sign_out_intent.dart';
import 'inbox_takeover.dart' show ShareInbox, ShareInboxOf;

export '../sign_out_ledger.dart'
    show ImportGate, ImportGateLedger, ImportGateRead;

/// Whether the account has anything of an import on disk: a queue file, staged bytes or a
/// sign-out marker. It looks and creates nothing.
bool importFolderHasData(Directory durable) {
  if (importSignOutPending(durable)) return true;
  final folder = '${durable.path}/$importQueueFolderName';
  bool exists(String path) =>
      FileSystemEntity.typeSync(path, followLinks: false) !=
      FileSystemEntityType.notFound;
  if (exists(importQueueFileFor(durable).path)) return true;
  final staging = Directory('$folder/$importStagingFolderName');
  if (!exists(staging.path)) return false;
  try {
    return staging.listSync(followLinks: false).isNotEmpty;
  } on Object {
    return true;
  }
}

// What a removal of an account's import renames the folder to: a sibling of it in the account's
// durable folder (so it is deleted with the account, and the rename is atomic), under a name that
// is not the import folder and that nothing reads as import data. The nonce is 16 hex digits.
const _discardedPrefix = 'import-removed-';
final _discardedName = RegExp(r'^import-removed-[0-9a-f]{16}$');

/// Whether a removal left a renamed import folder of the account of [durable] behind (a crash or
/// a delete that failed): [settleImportGate] sweeps it, and nothing else looks at it.
bool discardedImportsExist(Directory durable) => _discarded(durable).isNotEmpty;

List<String> _discarded(Directory durable) {
  try {
    return [
      for (final e in durable.listSync(followLinks: false))
        if (_discardedName.hasMatch(
          e.uri.pathSegments.lastWhere((p) => p.isNotEmpty),
        ))
          e.path,
    ];
  } on Object {
    return const [];
  }
}

// Deletes what removals left, links never followed; what cannot be deleted stays for the next look.
Future<void> _sweepDiscardedImports(Directory durable) async {
  for (final path in _discarded(durable)) {
    try {
      await _removePath(path);
    } on Object {
      // Kept for the next look: it holds the person's copies, and nothing reads it meanwhile.
    }
  }
}

/// The in-process lanes of [settleImportGate], one per account folder.
final Map<String, Future<void>> _gates = {};

/// Settles what the ledger leaves open for the account of [durable] and says where the gate
/// stands afterwards. It is the one place that acts on the ledger for an import:
///
/// * [ImportGate.clean]: nothing is done; a sign-out marker or fence that no ledger entry
///   explains is unknown history WITH data and is [ImportGate.ambiguous] (nothing is deleted).
/// * [ImportGate.settle]: no import data exists, so the entries are acknowledged and nothing is
///   created.
/// * [ImportGate.owedExplicit]: the cleanup an explicit sign-out left owed is finished (the whole
///   import folder of the account, no writer is open for it), and only then acknowledged; when
///   either step fails the gate stays shut.
/// * [ImportGate.waitForSignIn] and [ImportGate.ambiguous]: nothing is written, fenced or
///   deleted.
///
/// A ledger that cannot be READ (the read throws) is [ImportGate.ambiguous] whether or not data
/// exists; a ledger that was read and records nothing for an account with no data is clean (a
/// legacy selection with old fences locks nobody out, and nothing is created). One settle at a
/// time per folder in this isolate, and only while no other isolate or process owns the account's
/// import ([ImportGate.ownedElsewhere] otherwise).
Future<ImportGate> settleImportGate({
  required Directory durable,
  required AccountScope scope,
  required String accountKey,
  required ImportGateLedger ledger,
  ShareInboxOf? inbox,
}) => runOneAtATime(
  _gates,
  durable.path,
  () =>
      // Only the owner of the account's import may look at, clean or acknowledge it: another isolate
      // or process that owns it is waited out, not overruled.
      ImportOwner.guarded(
        durable,
        refused: ImportGate.ownedElsewhere,
        body: (owned) async {
          // What a removal left behind (see [removeUnfinishedImport]) is the owner's to finish.
          if (!owned.isNone) await _sweepDiscardedImports(durable);
          return _settle(
            durable,
            scope,
            accountKey,
            ledger,
            await _inboxOf(inbox),
            unowned: owned.isNone,
          );
        },
      ),
);

// The iPhone inbox, when this platform has one; a failure to find it is no inbox.
Future<ShareInbox?> _inboxOf(ShareInboxOf? find) async {
  if (find == null) return null;
  try {
    return await find();
  } on Object {
    return null;
  }
}

Future<ImportGate> _settle(
  Directory durable,
  AccountScope scope,
  String accountKey,
  ImportGateLedger ledger,
  ShareInbox? inbox, {
  required bool unowned,
}) async {
  // What the extension left for the account is import data too: an explicit sign-out owes its
  // deletion even when the app never made a queue for it.
  final hasData =
      importFolderHasData(durable) ||
      (inbox?.accountDirectory(scope).existsSync() ?? false);
  final ImportGateRead read;
  try {
    read = await ledger.read(accountKey, hasData: hasData);
  } on Object {
    // An actual read error hides what the ledger owes (it may be a completed explicit cleanup),
    // so the gate fails CLOSED whether or not there is data: no writer, no send, no deletion, no
    // queue made, and nothing remembered as clean: the next ask reads again.
    return ImportGate.ambiguous;
  }
  // Without an owner this settle has no lock against an import another engine starts meanwhile:
  // one that appeared since the look above was made under a ledger reading that knew nothing of
  // it, so nothing is acknowledged or cleaned for it. It is asked again.
  if (unowned &&
      FileSystemEntity.typeSync(
            '${durable.path}/$importQueueFolderName',
            followLinks: false,
          ) !=
          FileSystemEntityType.notFound) {
    return ImportGate.ownedElsewhere;
  }
  switch (read.gate) {
    case ImportGate.clean:
      return importSignOutPending(durable)
          ? ImportGate.ambiguous
          : ImportGate.clean;
    case ImportGate.settle:
      return await _acknowledged(ledger, accountKey, read)
          ? ImportGate.clean
          : ImportGate.ambiguous;
    case ImportGate.owedExplicit:
      final ImportSignOutResult result;
      try {
        result = await ImportSignOut(durable: durable, scope: scope).run();
      } on Object {
        return ImportGate.owedExplicit;
      }
      final cleaned =
          result.state == ImportSignOutState.clean ||
          result.state == ImportSignOutState.absent;
      if (!cleaned) return ImportGate.owedExplicit;
      if (inbox != null && !await inbox.deleteAccount(scope)) {
        return ImportGate.owedExplicit;
      }
      return await _acknowledged(ledger, accountKey, read)
          ? ImportGate.clean
          : ImportGate.owedExplicit;
    case ImportGate.waitForSignIn:
    case ImportGate.ambiguous:
    case ImportGate.ownedElsewhere:
      return read.gate;
  }
}

Future<bool> _acknowledged(
  ImportGateLedger ledger,
  String accountKey,
  ImportGateRead read,
) async {
  try {
    await ledger.acknowledge(accountKey, read.attemptIds);
    return true;
  } on Object {
    return false;
  }
}

/// How [removeUnfinishedImport] ended.
enum ImportRecoveryOutcome {
  /// The account's import folder is gone for good, its ledger entries are settled and no
  /// sign-out marker is left: the gate is clean.
  cleared,

  /// The gate is not ambiguous (any more): nothing was removed.
  notNeeded,

  /// An import or a cleanup of this account is running here, or another engine owns it:
  /// nothing was removed.
  inUse,

  /// The ledger could not be read, so it is not known what the account owes: nothing was removed.
  cannotCheck,

  /// The person, the account or the session moved on: nothing was removed.
  changed,

  /// Not everything went through: the account's folder could not be detached (nothing changed,
  /// the gate stays closed), or its copies could not be deleted yet or the entries stored. What is
  /// left holds no import for the account and is swept, and the entries settled, the next time the
  /// account is looked at.
  failed,
}

/// What the person is offered a recovery for: the ledger entries that keep the account's import
/// closed, as they were when the offer was made. A removal acts only while they are still exactly
/// these.
final class ImportRecoveryOffer {
  /// An offer for the entries [attemptIds] (empty for a marker no entry explains).
  const ImportRecoveryOffer(this.attemptIds);

  /// The ids of the open ledger entries the offer was made for.
  final Set<String> attemptIds;
}

/// The offer for the account of [durable], or null when it has none: no import on disk, a ledger
/// that cannot be read, or a gate that is not ambiguous (a sign-in awaited keeps its work, a clean
/// one needs no recovery). It only reads: nothing is owned, written or removed.
Future<ImportRecoveryOffer?> importRecoveryOffer({
  required Directory durable,
  required String accountKey,
  required ImportGateLedger ledger,
}) async {
  if (!importFolderHasData(durable)) return null;
  try {
    final read = await ledger.read(accountKey, hasData: true);
    final ambiguous =
        read.gate == ImportGate.ambiguous ||
        (read.gate == ImportGate.clean && importSignOutPending(durable));
    return ambiguous ? ImportRecoveryOffer(read.attemptIds) : null;
  } on Object {
    return null;
  }
}

/// Removes the unfinished import copies Photos holds for ONE account whose gate is
/// [ImportGate.ambiguous], because the person asked it to (photos-share-import 2.8, the user
/// recovery path): the account's `import` folder (the queue and every staged copy) and nothing
/// else, then the ledger entries [shown] (the ones the person was offered the removal for) are
/// acknowledged, and no others.
///
/// It never runs by itself, and it has no side effect before the removal (it does not settle,
/// clean or acknowledge anything the gate would). It removes nothing unless, under the account's
/// ownership and from a ledger it could read, the gate is ambiguous right now (not waiting for a
/// sign-in, whose work is kept; not owing an explicit cleanup, which is the gate's to finish), no
/// import or pass of this process runs for the account, and [stillCurrent] says the account the
/// person confirmed for is still the one.
///
/// The last check, the removal and the acknowledgement are ONE step under the ledger's lock
/// ([ImportGateLedger.settleExactly]): the open entries are exactly [shown] when the folder is
/// detached, and a sign-out another engine begins meanwhile waits for it, is never acknowledged
/// by it, and finds the account without an import. Because the lock is kept short, the step only
/// RENAMES the import folder to a uniquely named sibling; the sibling is deleted after the lock is
/// released, still under the ownership, and a crash or a failed delete leaves it for
/// [settleImportGate] to sweep. Links are removed, never followed. The sign-out intent that lives
/// only in memory is cleared by its own id. Originals on the phone and photos already in the
/// library are not touched.
Future<ImportRecoveryOutcome> removeUnfinishedImport({
  required Directory durable,
  required AccountScope scope,
  required String accountKey,
  required ImportGateLedger ledger,
  required Set<String> shown,
  required bool Function() stillCurrent,
}) => runOneAtATime(_gates, durable.path, () async {
  if (!stillCurrent()) return ImportRecoveryOutcome.changed;
  // A session or pass of this isolate that owns the account is not the recovery's to remove from
  // under (the gate of such an account is not ambiguous anyway).
  if (ImportOwner.heldHere(durable)) return ImportRecoveryOutcome.inUse;
  return ImportOwner.guarded(
    durable,
    refused: ImportRecoveryOutcome.inUse,
    body: (owned) async {
      if (owned.isNone) return ImportRecoveryOutcome.notNeeded;
      // A ledger that cannot be read hides what the account owes (the gate would call it
      // ambiguous too): nothing is removed on a guess.
      final ImportGateRead read;
      try {
        read = await ledger.read(accountKey, hasData: true);
      } on Object {
        return ImportRecoveryOutcome.cannotCheck;
      }
      if (!stillCurrent()) return ImportRecoveryOutcome.changed;
      final ambiguous =
          read.gate == ImportGate.ambiguous ||
          (read.gate == ImportGate.clean && importSignOutPending(durable));
      if (!ambiguous) return ImportRecoveryOutcome.notNeeded;
      // Whatever was added since the person was shown the offer is theirs to look at again.
      if (!_same(read.attemptIds, shown)) return ImportRecoveryOutcome.changed;
      final intent = await readSignOutIntent(durable);
      String? detached;
      var moved = false;
      final ImportSettled settled;
      try {
        settled = await ledger.settleExactly(
          accountKey,
          shown,
          detach: () async {
            if (!stillCurrent()) {
              moved = true;
              throw StateError('moved on');
            }
            detached = await _detachImportFolder(durable);
          },
        );
      } on Object {
        return ImportRecoveryOutcome.cannotCheck;
      }
      if (moved) return ImportRecoveryOutcome.changed;
      switch (settled) {
        case ImportSettled.changed:
          return ImportRecoveryOutcome.changed;
        case ImportSettled.detachFailed:
          return ImportRecoveryOutcome.failed;
        case ImportSettled.settled:
        case ImportSettled.acknowledgeFailed:
          break;
      }
      // The folder is detached: nothing in it can hold the account's entries open any more, and
      // the marker that lived inside it went with it. One kept only in memory is cleared here, by
      // the id it was read with: a newer one is never touched.
      if (intent != null) await clearSignOutIntent(durable, intent);
      var gone = true;
      if (detached case final path?) {
        try {
          await _removePath(path);
        } on Object {
          gone = false;
        }
      }
      return settled == ImportSettled.settled &&
              gone &&
              !importSignOutPending(durable)
          ? ImportRecoveryOutcome.cleared
          : ImportRecoveryOutcome.failed;
    },
  );
});

bool _same(Set<String> a, Set<String> b) =>
    a.length == b.length && a.containsAll(b);

final _random = Random.secure();

// The import folder (a link at its place included) renamed to a sibling: atomic, same filesystem.
// Returns where it went, or null when there was none.
Future<String?> _detachImportFolder(Directory durable) async {
  final from = '${durable.path}/$importQueueFolderName';
  final type = FileSystemEntity.typeSync(from, followLinks: false);
  if (type == FileSystemEntityType.notFound) return null;
  final nonce = List.generate(
    8,
    (_) => _random.nextInt(256).toRadixString(16).padLeft(2, '0'),
  ).join();
  final to = '${durable.path}/$_discardedPrefix$nonce';
  switch (type) {
    case FileSystemEntityType.link:
      await Link(from).rename(to);
    case FileSystemEntityType.directory:
      await Directory(from).rename(to);
    default:
      await File(from).rename(to);
  }
  return to;
}

// A folder, file or link: links are removed, never followed.
Future<void> _removePath(String path) async {
  switch (FileSystemEntity.typeSync(path, followLinks: false)) {
    case FileSystemEntityType.notFound:
      return;
    case FileSystemEntityType.link:
      await Link(path).delete();
    case FileSystemEntityType.directory:
      await Directory(path).delete(recursive: true);
    default:
      await File(path).delete();
  }
}
