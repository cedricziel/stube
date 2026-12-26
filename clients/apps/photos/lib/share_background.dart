import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart' show kDebugMode;
import 'package:http/http.dart' as http;
import 'package:stube_core/flutter.dart';
import 'package:stube_core/stube_core.dart';

import 'account_selection.dart';
import 'app_storage.dart';
import 'background_backup.dart' show HeadlessBackupParts;
import 'backup/account_scope.dart' show AccountScope;
import 'backup/backup_enrollment.dart' show backupScopeFor;
import 'backup/current_household.dart';
import 'backup/device_conditions.dart';
import 'backup/staging_space.dart';
import 'import/foreground_import.dart';
import 'import/import_composition.dart' show ImportSessionStamp;
import 'import/import_gate.dart';
import 'import/import_queue_file.dart';
import 'import/import_session.dart';
import 'import/share_import_setup.dart' show NoShareIntake;
import 'import/share_notice.dart';
import 'import/share_run_hold.dart';

/// How often a run looks for a sign-out of its account.
const _signOutLook = Duration(seconds: 1);

/// How long a run waits to learn the account's household.
const _answerWithin = Duration(seconds: 15);

/// What the headless engine does for the share task (photos-share-import 7.4): takes up what was
/// shared and not finished, for every signed-in account that has such a share. Each share goes to
/// the account it was made for, under its own choice about mobile data; an account that is signed
/// out waits. Nothing of backup is read or started.
///
/// True when nothing is left that would go on by itself, false when the task should be tried again.
Future<bool> runBackgroundShares({
  required Future<void> cancel,
  HeadlessBackupParts parts = const HeadlessBackupParts(),
}) async {
  final client = parts.httpClient ?? http.Client();
  try {
    final storage = await (parts.openStorage ?? openPhotosStorage)();
    final folder = storage.accounts;
    if (folder is! AccountFolderGranted) return false;
    final serversFile = FileServerStorage(storage.serversFile);
    final registry = (parts.debugServers ?? kDebugMode)
        ? ServerRegistry.debug(httpClient: client, storage: serversFile)
        : ServerRegistry.release(httpClient: client, storage: serversFile);
    await registry.load();
    final sessions = AccountSessions(
      base: folder.base,
      secrets: parts.secrets ?? FlutterSecretStore(),
      hooks: const AccountSignOutHooks.none(),
      httpClient: client,
    );
    final restored = await sessions.restore(registry.servers);
    if (restored.storage != RestoreStorage.ok) return false;
    return await runBackgroundSharesFor(
      restored.sessions,
      folder.base,
      client,
      cancel,
      parts,
    );
  } on Object {
    return false;
  } finally {
    if (parts.httpClient == null) client.close();
  }
}

/// [runBackgroundShares] for the signed-in [sessions], whose folders are under [base].
Future<bool> runBackgroundSharesFor(
  List<AccountSession> sessions,
  Directory base,
  http.Client client,
  Future<void> cancel,
  HeadlessBackupParts parts, {
  Future<int> Function(Directory directory)? freeSpace,
  ShareNoticePoster notices = const MethodChannelShareNotices(),
}) async {
  var over = false;
  unawaited(cancel.then((_) => over = true));
  var done = true;
  for (final session in sessions) {
    final record = session.record;
    final durable = AccountDirectories(base)
        .durableFor(record.server, record.accountId);
    // Looked at before anything is opened: most accounts never had a share.
    if (!importQueueFileFor(durable).existsSync()) continue;
    if (over) return false;
    try {
      done &= await _takeUp(
        session,
        base,
        durable,
        client,
        cancel,
        parts,
        freeSpace ?? (directory) => freeBytesOf(directory)(),
        notices,
      );
    } on Object {
      done = false;
    }
  }
  return done && !over;
}

Future<bool> _takeUp(
  AccountSession session,
  Directory base,
  Directory durable,
  http.Client client,
  Future<void> cancel,
  HeadlessBackupParts parts,
  Future<int> Function(Directory directory) freeSpace,
  ShareNoticePoster notices,
) async {
  var over = false;
  unawaited(cancel.then((_) => over = true));
  Future<void> ignoreFailure(AccountSession _) async {}
  final record = session.record;
  final scope = backupScopeFor(record.server, record.accountId);
  final accountKey = record.accountKey;
  final told = ShareNotices(
    record: shareNoticesFileFor(durable),
    account: accountKey,
    poster: notices,
  );
  // Before the server is asked: a week without it is when the person has to be told.
  await _tellFromQueue(durable, scope, told);
  final read =
      parts.currentHousehold ??
      currentHouseholdReader(
        session: session,
        httpClient: client,
        isCurrent: () => !over,
        onAuthenticationFailure: ignoreFailure,
      );
  // A server that does not answer must not hold the one engine: a yield leaves at once.
  final household = await Future.any([
    read().timeout(_answerWithin),
    cancel.then((_) => null),
  ]);
  if (household == null || over) return false;
  final selection = AccountSelection(File('${base.path}/selection.json'));
  await selection.load();
  final stamp = ImportSessionStamp(
    scope: scope,
    household: household,
    tokenGeneration: 1,
    aclEpoch: 0,
  );
  final import = ImportSession(
    session: session,
    durable: durable,
    scope: scope,
    stamp: () => stamp,
    bridge: const NoShareIntake(),
    httpClient: client,
    conditions: parts.conditions ?? deviceConditionsFrom(),
    freeSpace: freeSpace,
    onAuthenticationFailure: ignoreFailure,
    ledger: selection,
    photosModuleOn: (session) => session.server.info.hasModule('photos'),
  );
  // Taken back by the system, or the person signed this account out: ending the import stops
  // its runs and keeps their place. The app cannot tell this engine of a sign-out, so it looks.
  final signedOut = Completer<void>();
  final fence = (await selection.load()).signOutFences[accountKey];
  final watch = Timer.periodic(_signOutLook, (_) async {
    final now = (await selection.load()).signOutFences[accountKey];
    if (now != fence && !signedOut.isCompleted) signedOut.complete();
  });
  final stop = Future.any([cancel, signedOut.future]);
  unawaited(stop.then((_) => import.end()));
  try {
    final opening = await import.tryOpen();
    switch (opening) {
      case ImportOpened(:final composition):
        final settled = await settleShares(composition.engine, stop);
        if (!signedOut.isCompleted) {
          await told.sync(
            await composition.engine.queue.heldForTheWeek(DateTime.now()),
          );
        }
        return settled;
      // The app, or another run, has it: asked again.
      case ImportHeldElsewhere():
        return false;
      // A read or a write that failed may pass; anything else does not open by waiting.
      case ImportClosed():
        return !over && !import.failedToOpen;
    }
  } finally {
    watch.cancel();
    await import.end();
    // What the sign-out owes can only be done by whoever owns the account: this run, just now.
    if (signedOut.isCompleted) {
      await notices.forget(accountKey);
      await settleImportGate(
        durable: durable,
        scope: scope,
        accountKey: accountKey,
        ledger: selection,
      );
    }
  }
}

// Reads the queue without owning or changing it. A week that ran out counts even when no run
// could hold the file yet.
Future<void> _tellFromQueue(
  Directory durable,
  AccountScope scope,
  ShareNotices notices,
) async {
  try {
    final queue = await openExistingImportQueue(
      importQueueFileFor(durable),
      scope,
    );
    if (queue == null) return;
    try {
      await notices.sync(
        await queue.heldForTheWeek(DateTime.now(), overdue: true),
      );
    } finally {
      await queue.close();
    }
  } on Object {
    // A queue that cannot be read now is looked at again after the run opened it.
  }
}

/// Waits until no share of [engine] is at work. A wait that may be over in a moment is waited out
/// for [ShareRunHold.grace]. True when nothing is left that goes on by itself; false for a wait
/// the task has to be started again for, and once [cancel] completes.
Future<bool> settleShares(ForegroundImport engine, Future<void> cancel) async {
  final by = {for (final p in engine.readings()) p.batchId: p};
  final changed = StreamController<void>();
  final sub = engine.progress.listen((p) {
    by[p.batchId] = p;
    changed.add(null);
  });
  final events = StreamIterator(changed.stream);
  var over = false;
  unawaited(
    cancel.then((_) {
      over = true;
      if (!changed.isClosed) changed.add(null);
    }),
  );
  try {
    while (!over) {
      if (!by.values.any(shareGoes)) {
        if (!by.values.any(shareGoesOnSoon)) break;
        final went = await events.moveNext().timeout(
          ShareRunHold.grace,
          onTimeout: () => false,
        );
        if (!went) break;
        continue;
      }
      await events.moveNext();
    }
    return !over && !by.values.any((p) => shareGoes(p) || p.goesOnByItself);
  } finally {
    await sub.cancel();
    unawaited(changed.close());
  }
}
