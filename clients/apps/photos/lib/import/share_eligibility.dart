import 'dart:async';

import 'import_queue.dart';
import 'staging_adoption.dart';
import 'staging_area.dart';

/// A signed-in account of a session that is bound to a household: what a
/// share can go to (design D14).
final class EligibleAccount {
  /// The session of [scope], bound to [household].
  const EligibleAccount({required this.scope, required this.household});

  /// The server and account.
  final AccountScope scope;

  /// The id of the household the session is bound to.
  final String household;

  @override
  bool operator ==(Object other) =>
      other is EligibleAccount &&
      other.scope == scope &&
      other.household == household;

  @override
  int get hashCode => Object.hash(scope, household);

  @override
  String toString() => 'EligibleAccount(…)';
}

/// Why a share is not taken, or why it stops.
enum Ineligible {
  /// No account is signed in.
  noAccount,

  /// Accounts are signed in but none is bound to a household.
  noHousehold,

  /// The Photos module is off.
  moduleOff,

  /// iOS: no snapshot exists.
  snapshotMissing,

  /// iOS: the snapshot cannot be read.
  snapshotUnreadable,

  /// iOS: the snapshot is of a newer schema than this build knows.
  snapshotNewerSchema,

  /// iOS: the snapshot is older than the freshness limit.
  snapshotStale,

  /// iOS: the snapshot lists no account with a household.
  snapshotEmpty,

  /// The chosen account is no longer signed in.
  signedOut,

  /// The chosen account is bound to another household now.
  householdChanged,

  /// The sign-in, sign-out, switch or household generation moved.
  generationChanged,

  /// What the app knows could not be read: fails closed.
  unavailable,
}

/// What the app knows at one moment: the answer of an injected reader.
sealed class EligibilityRead {
  const EligibilityRead();
}

/// The sessions as they are: from `AccountSessions` on Android, from a fresh
/// snapshot on iOS.
final class EligibilityView extends EligibilityRead {
  /// A reading of [generation]: the household-bound [accounts], the signed-in
  /// ones without a household ([unbound]) and the [signedOut] ones, which the
  /// app knows were explicitly signed out.
  const EligibilityView({
    required this.generation,
    this.accounts = const [],
    this.unbound = const {},
    this.signedOut = const {},
    this.photosModuleOn = true,
  });

  /// Bumped on every sign-in, sign-out, account switch and household change.
  final int generation;

  /// The signed-in accounts that have a household.
  final List<EligibleAccount> accounts;

  /// The signed-in accounts without one.
  final Set<AccountScope> unbound;

  /// The accounts explicitly signed out.
  final Set<AccountScope> signedOut;

  /// Whether the Photos module is on.
  final bool photosModuleOn;
}

/// The reading failed or is of no use: [reason] says why.
final class SnapshotProblem extends EligibilityRead {
  /// A reading that cannot be used, for [reason].
  const SnapshotProblem(this.reason);

  /// The cause.
  final Ineligible reason;
}

/// An account as the App Group snapshot lists it.
final class SnapshotAccount {
  /// [scope] with [household], or none.
  const SnapshotAccount({required this.scope, required this.household});

  /// The server and account.
  final AccountScope scope;

  /// The household, or null when the session has none.
  final String? household;
}

/// The non-secret snapshot the app writes for the iOS Share extension (D8,
/// D14). Reading and storing the file is the platform's; this is its meaning.
final class ShareSnapshot {
  /// A snapshot of [schema] written at [writtenAt] for [generation].
  const ShareSnapshot({
    required this.schema,
    required this.writtenAt,
    required this.generation,
    required this.accounts,
    this.photosModuleOn = true,
  });

  /// The schema this build knows.
  static const int knownSchema = 1;

  /// How old a snapshot may be and still be used.
  static const Duration maxAge = Duration(days: 7);

  /// The snapshot's schema version.
  final int schema;

  /// When the app wrote it.
  final DateTime writtenAt;

  /// The generation the app had bumped to.
  final int generation;

  /// The accounts it lists.
  final List<SnapshotAccount> accounts;

  /// Whether the Photos module was on.
  final bool photosModuleOn;

  /// What it says at [now], or why it is of no use: a newer schema, older
  /// than [maxAge], or listing no account with a household.
  EligibilityRead read(DateTime now) {
    if (schema > knownSchema) {
      return const SnapshotProblem(Ineligible.snapshotNewerSchema);
    }
    if (now.difference(writtenAt) > maxAge) {
      return const SnapshotProblem(Ineligible.snapshotStale);
    }
    final bound = [
      for (final a in accounts)
        if (a.household != null)
          EligibleAccount(scope: a.scope, household: a.household!),
    ];
    if (bound.isEmpty) return const SnapshotProblem(Ineligible.snapshotEmpty);
    return EligibilityView(
      generation: generation,
      accounts: bound,
      unbound: {
        for (final a in accounts)
          if (a.household == null) a.scope,
      },
      photosModuleOn: photosModuleOn,
    );
  }
}

/// Reads the snapshot through [reader] (null: there is none; a throw: it
/// cannot be read) and says what it means at [now].
Future<EligibilityRead> readSnapshot(
  Future<ShareSnapshot?> Function() reader,
  DateTime now,
) async {
  try {
    final snapshot = await reader();
    if (snapshot == null) {
      return const SnapshotProblem(Ineligible.snapshotMissing);
    }
    return snapshot.read(now);
  } on Object {
    return const SnapshotProblem(Ineligible.snapshotUnreadable);
  }
}

/// Whether a share can be taken now.
sealed class Eligibility {
  const Eligibility();
}

/// A share can be taken for [accounts], at [generation].
final class Eligible extends Eligibility {
  /// Eligible accounts of one generation.
  const Eligible(this.accounts, this.generation);

  /// The household-bound accounts to offer.
  final List<EligibleAccount> accounts;

  /// The generation this answer is for.
  final int generation;
}

/// A share cannot be taken: nothing is copied, queued or sent.
final class NotEligible extends Eligibility {
  /// Not eligible for [reason].
  const NotEligible(this.reason);

  /// The cause.
  final Ineligible reason;
}

/// Judges a reading: an account with a household, the module on, and for iOS a
/// usable snapshot.
Eligibility judge(EligibilityRead read) {
  if (read is SnapshotProblem) return NotEligible(read.reason);
  final view = read as EligibilityView;
  if (!view.photosModuleOn) return const NotEligible(Ineligible.moduleOff);
  if (view.accounts.isEmpty) {
    return NotEligible(
      view.unbound.isEmpty ? Ineligible.noAccount : Ineligible.noHousehold,
    );
  }
  return Eligible(view.accounts, view.generation);
}

/// The reader of what the app knows now; asked every time, never cached.
typedef EligibilityReader = Future<EligibilityRead> Function();

/// The result of staging a share.
sealed class StageOutcome {
  const StageOutcome();
}

/// The share was eligible and went to staging.
final class Staged extends StageOutcome {
  /// [result] of the copy, made under [generation].
  const Staged(this.result, this.generation);

  /// What staging did.
  final StagingResult result;

  /// The generation the check was made under.
  final int generation;
}

/// The share was not eligible: no file was opened and nothing was staged.
final class StageRefused extends StageOutcome {
  /// Refused for [reason].
  const StageRefused(this.reason);

  /// The cause.
  final Ineligible reason;
}

/// The result of the confirmation check.
sealed class ConfirmOutcome {
  const ConfirmOutcome();
}

/// The batch is confirmed for the household checked.
final class Confirmed extends ConfirmOutcome {
  /// A confirmed batch.
  const Confirmed();
}

/// Nothing was confirmed or adopted.
final class ConfirmRefused extends ConfirmOutcome {
  /// Refused for [reason]; [deleted] says whether the unconfirmed bytes were
  /// deleted by this call.
  const ConfirmRefused(this.reason, {required this.deleted});

  /// The cause.
  final Ineligible reason;

  /// Whether the not yet confirmed staging was deleted.
  final bool deleted;
}

/// What adoption did with a confirmed batch.
enum Adoption {
  /// Adopted for the session's household.
  adopted,

  /// Adopted for the household it was confirmed in while the session is bound
  /// to another: nothing is sent, nothing is deleted (D11, D12).
  parked,

  /// The account was explicitly signed out: not adopted, staging deleted.
  deleted,

  /// The app cannot place the account now (unknown, module off, unreadable
  /// reading): nothing adopted, nothing deleted.
  waiting,

  /// The batch, queue or area belong to another generation or are gone:
  /// nothing adopted, nothing deleted.
  stale,
}

/// The eligibility of a share for one account and one generation, checked
/// before any copy, at confirmation and at adoption (design D14).
///
/// The gate holds the staging [area] (and the [queue] handle) of one generation
/// of the account. Every check asks [read] again. A failure before
/// confirmation deletes what was staged and not confirmed; a confirmed batch
/// is deleted only for an explicitly signed-out account and is parked, never
/// deleted, for another household. An answer that arrives after the account
/// signed out reaches only this generation's own staging (the area's epoch) and
/// never adopts into a newer one (the queue's epoch).
final class ShareGate {
  /// A gate for [area], asking [read]; [queue] is the handle of the same
  /// generation.
  ShareGate({required this.read, required this.area, this.queue});

  /// Reads what the app knows now.
  final EligibilityReader read;

  /// This generation's staging.
  final StagingArea area;

  /// This generation's queue handle, when there is one.
  final ImportQueue? queue;

  // This handle took the sign-out: its answers are late.
  bool get _closed => queue?.isClosing ?? false;

  Future<EligibilityRead> _ask() async {
    try {
      return await read();
    } on Object {
      return const SnapshotProblem(Ineligible.unavailable);
    }
  }

  /// Whether a share can be taken, and for which accounts.
  Future<Eligibility> check() async => judge(await _ask());

  /// Stages the share for [account] as batch [batchId] after the check; no
  /// item is opened when the share is not eligible.
  Future<StageOutcome> stage(
    String batchId,
    EligibleAccount account,
    int generation,
    List<IncomingItem> items, {
    List<String> waiting = const [],
  }) async {
    final eligibility = judge(await _ask());
    if (eligibility is NotEligible) return StageRefused(eligibility.reason);
    final ok = eligibility as Eligible;
    if (_closed || account.scope != area.scope) {
      return const StageRefused(Ineligible.generationChanged);
    }
    if (!ok.accounts.contains(account)) {
      return StageRefused(
        ok.accounts.any((a) => a.scope == account.scope)
            ? Ineligible.householdChanged
            : Ineligible.noAccount,
      );
    }
    if (ok.generation != generation) {
      return const StageRefused(Ineligible.generationChanged);
    }
    final result = await area.stageShare(batchId, items, waiting: waiting);
    return Staged(result, ok.generation);
  }

  Ineligible? _failure(
    EligibilityRead read,
    EligibleAccount account,
    int generation,
  ) {
    if (read is SnapshotProblem) return read.reason;
    final view = read as EligibilityView;
    if (!view.photosModuleOn) return Ineligible.moduleOff;
    if (!view.accounts.contains(account)) {
      return view.accounts.any((a) => a.scope == account.scope) ||
              view.unbound.contains(account.scope)
          ? Ineligible.householdChanged
          : Ineligible.signedOut;
    }
    return view.generation == generation ? null : Ineligible.generationChanged;
  }

  /// Checks the same things again when the person confirms. On a pass the
  /// batch is confirmed for [account]'s household; on a failure nothing is
  /// confirmed and the staged, not yet confirmed bytes are deleted at once.
  Future<ConfirmOutcome> confirm(
    String batchId,
    EligibleAccount account,
    int generation,
  ) async {
    final reason = _failure(await _ask(), account, generation);
    if (_closed) {
      // The sign-out of this generation owns the cleanup.
      return ConfirmRefused(
        reason ?? Ineligible.generationChanged,
        deleted: false,
      );
    }
    if (reason != null) {
      return ConfirmRefused(reason, deleted: await _deleteUnconfirmed(batchId));
    }
    final staged = await area.batch(batchId);
    if (staged == null) {
      return const ConfirmRefused(Ineligible.unavailable, deleted: false);
    }
    try {
      await staged.confirm(householdId: account.household);
    } on StateError {
      return const ConfirmRefused(Ineligible.unavailable, deleted: false);
    }
    return const Confirmed();
  }

  // Only a batch that is still staging or unconfirmed, only in this
  // generation's own directory: a late answer cannot reach a confirmed batch or
  // a newer session's bytes.
  Future<bool> _deleteUnconfirmed(String batchId) async {
    try {
      final staged = await area.batch(batchId);
      if (staged == null) return false;
      final phase = staged.manifest.phase;
      if (phase != StagingPhase.staging && phase != StagingPhase.unconfirmed) {
        return false;
      }
      await area.deleteBatch(batchId);
      return true;
    } on Object {
      return false;
    }
  }

  /// Adopts the confirmed batch [batchId] into [queue] by the rules of D14:
  /// an explicitly signed-out account loses it; another household parks it
  /// (adopted for the household it was confirmed in, never deleted); an
  /// account the app cannot place waits.
  Future<Adoption> adopt(String batchId, ImportQueue queue) async {
    final read = await _ask();
    final staged = await area.batch(batchId);
    if (staged == null) return Adoption.stale;
    final manifest = staged.manifest;
    if (manifest.phase != StagingPhase.confirmed &&
        manifest.phase != StagingPhase.adopted) {
      return Adoption.waiting;
    }
    if (read is! EligibilityView || !read.photosModuleOn) {
      return Adoption.waiting;
    }
    final scope = area.scope;
    if (read.signedOut.contains(scope)) {
      await area.deleteBatch(batchId);
      return Adoption.deleted;
    }
    final bound = read.accounts.where((a) => a.scope == scope).toList();
    if (bound.isEmpty && !read.unbound.contains(scope)) return Adoption.waiting;
    try {
      await area.adopt(batchId, queue);
    } on StagingGenerationMismatch {
      return Adoption.stale;
    } on StagingScopeMismatch {
      return Adoption.stale;
    } on ImportStaleGeneration {
      return Adoption.stale;
    } on ImportAccountClosing {
      return Adoption.stale;
    }
    return bound.any((a) => a.household == manifest.householdId)
        ? Adoption.adopted
        : Adoption.parked;
  }
}
