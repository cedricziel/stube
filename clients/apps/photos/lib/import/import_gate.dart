import 'dart:async';
import 'dart:io';

import '../sign_out_ledger.dart';
import 'import_owner.dart';
import 'import_queue.dart' show AccountScope;
import 'import_queue_file.dart';
import 'import_sign_out.dart';
import 'import_sign_out_intent.dart';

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
}) => runOneAtATime(
  _gates,
  durable.path,
  () =>
      // Only the owner of the account's import may look at, clean or acknowledge it: another isolate
      // or process that owns it is waited out, not overruled.
      ImportOwner.guarded(
        durable,
        refused: ImportGate.ownedElsewhere,
        body: (owned) =>
            _settle(durable, scope, accountKey, ledger, unowned: owned.isNone),
      ),
);

Future<ImportGate> _settle(
  Directory durable,
  AccountScope scope,
  String accountKey,
  ImportGateLedger ledger, {
  required bool unowned,
}) async {
  final hasData = importFolderHasData(durable);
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
  /// The account's import folder is gone and its ledger entries are settled: the gate is clean.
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

  /// Something could not be deleted: what is left stays, the gate stays closed, and it can be
  /// tried again.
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
/// It never runs by itself. It removes nothing unless, under the account's ownership and from a
/// ledger it could read, the gate is ambiguous right now (not waiting for a sign-in, whose work is
/// kept), no import or pass of this process runs for the account, the open ledger entries are
/// still exactly [shown] right before the removal (a newer sign-out attempt makes it `changed`,
/// and is never acknowledged by it), and [stillCurrent] says the account the person confirmed for
/// is still the one. Links inside the folder are removed, never followed. Originals on the phone
/// and photos already in the library are not touched. The last check and the removal are not one
/// atomic step against another engine's ledger write; that engine cannot take the account's import
/// meanwhile, since this holds its ownership.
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
      if (await _openEntries(ledger, accountKey) == null) {
        return ImportRecoveryOutcome.cannotCheck;
      }
      if (!stillCurrent()) return ImportRecoveryOutcome.changed;
      final gate = await _settle(
        durable,
        scope,
        accountKey,
        ledger,
        unowned: false,
      );
      if (gate != ImportGate.ambiguous) return ImportRecoveryOutcome.notNeeded;
      // The entries again, right before the destructive step: whatever was added since the
      // person was shown the offer is theirs to look at again.
      final latest = await _openEntries(ledger, accountKey);
      if (latest == null) return ImportRecoveryOutcome.cannotCheck;
      final same = latest.length == shown.length && latest.containsAll(shown);
      if (!stillCurrent() || !same) return ImportRecoveryOutcome.changed;
      try {
        await _removeImportFolder(durable);
      } on Object {
        return ImportRecoveryOutcome.failed;
      }
      if (shown.isEmpty) return ImportRecoveryOutcome.cleared;
      try {
        await ledger.acknowledge(accountKey, shown);
      } on Object {
        return ImportRecoveryOutcome.failed;
      }
      return ImportRecoveryOutcome.cleared;
    },
  );
});

Future<Set<String>?> _openEntries(
  ImportGateLedger ledger,
  String accountKey,
) async {
  try {
    return (await ledger.read(accountKey, hasData: true)).attemptIds;
  } on Object {
    return null;
  }
}

// The account's whole import folder, a link at its place included: links are removed, never
// followed.
Future<void> _removeImportFolder(Directory durable) async {
  final path = '${durable.path}/$importQueueFolderName';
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
