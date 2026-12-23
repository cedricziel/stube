import 'dart:collection';
import 'dart:io';

import 'package:flutter/foundation.dart' show visibleForTesting;
import 'package:stube_core/stube_core.dart';

import 'account_selection.dart';
import 'import/import_queue.dart' show AccountScope;
import 'import/import_sign_out.dart';
import 'import/import_sign_out_intent.dart' show importSignOutPending;
import 'import/inbox_takeover.dart' show ShareInboxOf;
import 'sign_out_ledger.dart';

/// The sign-out being carried out: the exact session, the attempt it runs under and what the
/// import cleanup (an explicit one only) reported. Held in memory for the SDK's hook, which gets
/// no reason; a crash loses it, and the ledger then says only that the attempt was begun.
final class SignOutRun {
  /// A run of [attempt] for [session].
  SignOutRun(this.session, this.attempt);

  /// The session being signed out.
  final AccountSession session;

  /// The attempt this run is.
  final SignOutRecoveryAttempt attempt;

  /// Why it was begun.
  SignOutCause get cause => attempt.cause;

  /// The whole import folder of the account was removed and its marker is gone.
  bool importCleaned = false;

  /// The ledger entries of the account that were open when the cleanup began: what it covered.
  Set<String> covered = const {};
}

/// The runs in progress, keyed by the IDENTITY of the account record the SDK hands its hook
/// (`hook(session.record)`): never by the account key and never by the optional session id, so a
/// newer attempt, or a newer session of the same account, cannot be mistaken for this one.
final class SignOutRuns {
  final HashMap<AccountRecord, SignOutRun> _byRecord =
      HashMap<AccountRecord, SignOutRun>.identity();

  /// Registers [run], replacing an earlier run for the very same record.
  void register(SignOutRun run) => _byRecord[run.session.record] = run;

  /// Forgets [run] once it is over, unless a newer run replaced it.
  void finish(SignOutRun run) {
    if (identical(_byRecord[run.session.record], run)) {
      _byRecord.remove(run.session.record);
    }
  }

  /// The run registered for exactly this [record], or null.
  SignOutRun? forRecord(AccountRecord record) => _byRecord[record];
}

/// What the sign-out hook does for the import of the account being signed out.
///
/// Only a sign-out the person chose destroys anything, and only while the run it captured at its
/// start is still the one registered for the exact record, the attempt is still the latest of the
/// account and the ledger still names it as explicit. That is checked again after every await and
/// right before the destructive step; a hook that finds otherwise (stale, replaced, lost cause)
/// touches nothing: no fence, no deletion, no acknowledgement.
///
/// It is isolate-local: a replacement between the last look and the destructive step can still go
/// through, and nothing here is atomic across processes (a pre-activation requirement).
final class SignOutImportHook {
  /// A hook over [runs] and [selection].
  SignOutImportHook({
    required this.runs,
    required this.selection,
    this.inbox,
    @visibleForTesting this.probe,
  });

  /// Where the iPhone Share extension keeps what the person confirmed for the account: an
  /// explicit sign-out deletes the account's part of it with the import, and is owed until it did.
  final ShareInboxOf? inbox;

  /// The runs in progress.
  final SignOutRuns runs;

  /// The ledger.
  final AccountSelection selection;

  /// Awaited at 'looked' (after the first look says this run is the current one) and 'cleaned'
  /// (after the cleanup, before it is acknowledged): where a test makes the world move.
  final Future<void> Function(String step)? probe;

  /// Cleans the import of [account] if this hook call belongs to a current explicit sign-out.
  /// [stopImport] first stops the account's running import and retires its screens (it may
  /// await); it is never destructive.
  Future<void> cleanup({
    required AccountRecord account,
    required Directory durable,
    required AccountScope scope,
    Future<void> Function()? stopImport,
  }) async {
    final run = runs.forRecord(account);
    if (stopImport != null) await stopImport();
    if (run == null || !await _current(run, account)) return;
    try {
      run.covered = await AccountSelection(
        selection.file,
        log: (_) {},
      ).openEntries(account.accountKey);
    } on Object {
      return;
    }
    await probe?.call('looked');
    final result = await ImportSignOut(
      durable: durable,
      scope: scope,
    ).run(stillMine: () => _current(run, account));
    // The acknowledgement is only ever for a run that is still the one: a stale hook neither
    // records nor withholds anything for a newer attempt.
    await probe?.call('cleaned');
    run.importCleaned =
        (result.state == ImportSignOutState.clean ||
            result.state == ImportSignOutState.absent) &&
        !importSignOutPending(durable) &&
        await _current(run, account) &&
        await _inboxDeleted(scope);
  }

  // True when the extension holds nothing of the account any more (also where there is no
  // extension); a failure keeps the cleanup owed, so the gate deletes it again.
  Future<bool> _inboxDeleted(AccountScope scope) async {
    final find = inbox;
    if (find == null) return true;
    try {
      final found = await find();
      return found == null || await found.deleteAccount(scope);
    } on Object {
      return false;
    }
  }

  // Asked after every wait. The ledger is read from the file again, so the answer is the durable
  // one; every comparison below happens AFTER that read, never before it.
  Future<bool> _current(SignOutRun run, AccountRecord account) async {
    // A reader of its own: it neither waits behind nor changes what the app's store has queued,
    // and what it answers is what the file says now.
    final reader = AccountSelection(selection.file, log: (_) {});
    final Selection stored;
    try {
      stored = await reader.load();
    } on Object {
      return false;
    }
    if (!reader.hasLoaded) return false;
    if (run.cause != SignOutCause.explicit ||
        !identical(runs.forRecord(account), run) ||
        !identical(run.session.record, account)) {
      return false;
    }
    final key = account.accountKey;
    if (stored.signOutFences[key] != run.attempt.attemptId) return false;
    final entry = stored.signOutAttempts[run.attempt.attemptId];
    return entry != null &&
        entry.cause == SignOutCause.explicit &&
        entry.accountKey == key;
  }
}
