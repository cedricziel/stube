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
