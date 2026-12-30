import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';

import 'import_owner.dart';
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

  /// Whether the household id names a household: an empty or blank one never
  /// does, and an account with one is as good as unbound.
  bool get hasHousehold => household.trim().isNotEmpty;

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

  /// The staged batch is not the one the check was made for (another account,
  /// household, generation or instance of the batch id): nothing is touched.
  stagedMismatch,

  /// The batch was already confirmed or refused by another call.
  alreadyDecided,

  /// The share ended (cancelled or finished) while the platform copied it:
  /// nothing was staged.
  shareEnded,

  /// The person's choices are malformed (an album id that is not a global id,
  /// a role that is not `owner` or `editor`, an acknowledgement that does not
  /// fit its album or time): nothing was confirmed, the share stays staged for
  /// a corrected choice.
  choiceInvalid,

  /// The person's choices were not made as this account, for this share,
  /// household and epoch (or do not say): nothing was confirmed.
  choiceStale,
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

/// An album of an account as the app last saw it: id and name only, with the
/// time it was seen. Never a count, a role or a claim about who can see it.
final class SnapshotAlbum {
  /// The album [id] named [name] when the app listed albums at [seenAt].
  const SnapshotAlbum({
    required this.id,
    required this.name,
    required this.seenAt,
  });

  /// The album's global id.
  final String id;

  /// Its title.
  final String name;

  /// When the app last saw it in the account's list.
  final DateTime seenAt;
}

/// An account as the App Group snapshot lists it.
final class SnapshotAccount {
  /// [scope] with [household], or none.
  const SnapshotAccount({
    required this.scope,
    required this.household,
    this.label = '',
    this.signIn,
    this.albums = const [],
    this.language,
  });

  /// The server and account.
  final AccountScope scope;

  /// The household, or null when the session has none.
  final String? household;

  /// The privacy-safe words the sheet names the account with.
  final String label;

  /// An opaque, non-secret name of this account's current sign-in: a new
  /// sign-in has another one. A batch the Share extension confirmed carries it,
  /// and the app adopts the batch only for the sign-in it was made under.
  final String? signIn;

  /// The account's own albums as last seen.
  final List<SnapshotAlbum> albums;

  /// The tag of the language chosen for the account, or null for the phone's.
  final String? language;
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
    this.active,
    this.photosModuleOn = true,
  });

  /// The schema this build knows.
  static const int knownSchema = 1;

  /// How old a snapshot may be and still be used.
  static const Duration maxAge = Duration(days: 30);

  /// The snapshot's schema version.
  final int schema;

  /// When the app wrote it.
  final DateTime writtenAt;

  /// The generation the app had bumped to.
  final int generation;

  /// The accounts it lists.
  final List<SnapshotAccount> accounts;

  /// The account the app had in front, or null when none was.
  final AccountScope? active;

  /// Whether the Photos module was on.
  final bool photosModuleOn;

  /// What it says at [now], or why it is of no use: a newer schema, older
  /// than [maxAge], or listing no account with a household.
  EligibilityRead read(DateTime now) {
    if (schema < 1) return const SnapshotProblem(Ineligible.snapshotUnreadable);
    if (schema > knownSchema) {
      return const SnapshotProblem(Ineligible.snapshotNewerSchema);
    }
    if (now.difference(writtenAt) > maxAge) {
      return const SnapshotProblem(Ineligible.snapshotStale);
    }
    bool named(SnapshotAccount a) => a.household?.trim().isNotEmpty ?? false;
    final bound = [
      for (final a in accounts)
        if (named(a)) EligibleAccount(scope: a.scope, household: a.household!),
    ];
    if (bound.isEmpty) return const SnapshotProblem(Ineligible.snapshotEmpty);
    return EligibilityView(
      generation: generation,
      accounts: bound,
      unbound: {
        for (final a in accounts)
          if (!named(a)) a.scope,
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
  final bound = [
    for (final a in view.accounts)
      if (a.hasHousehold) a,
  ];
  if (bound.isEmpty) {
    return NotEligible(
      view.unbound.isEmpty && view.accounts.isEmpty
          ? Ineligible.noAccount
          : Ineligible.noHousehold,
    );
  }
  return Eligible(bound, view.generation);
}

/// The reader of what the app knows now; asked every time, never cached.
typedef EligibilityReader = Future<EligibilityRead> Function();

/// A staged, not yet confirmed batch and what it was staged for: the server,
/// account, household and generation the person picked, the area's epoch and the
/// batch's own manifest instance. Only [ShareGate.stage] makes one, and
/// [ShareGate.confirm] takes nothing else: no caller-supplied account,
/// household or generation can replace what was staged.
///
/// It lives in memory: after a restart the batch cannot be confirmed any more
/// (it is expired by the sweeper after 24 hours without a lease).
final class StagedShare {
  StagedShare._(
    this.batchId,
    this._account,
    this._generation,
    this._epoch,
    this._owner,
    this._createdAt,
    this.result,
  );

  /// The batch's id.
  final String batchId;
  final EligibleAccount _account;
  final int _generation;
  final int _epoch;
  final String _owner;
  final DateTime _createdAt;

  /// What staging did.
  final ShareStaged result;

  /// The account and household the batch was staged for.
  EligibleAccount get account => _account;

  /// The generation the check was made under.
  int get generation => _generation;

  /// The staging epoch the batch was staged under: the one its decisions are
  /// bound to, whatever account is current later.
  int get epoch => _epoch;
}

/// The result of staging a share.
sealed class StageOutcome {
  const StageOutcome();
}

/// The share was eligible and went to staging.
final class Staged extends StageOutcome {
  /// The staged share.
  const Staged(
    this.share, {
    this.unsupported = const [],
    this.unidentified = const [],
    this.unreadable = const [],
    this.tooSlow = const [],
    this.noSpace = const [],
    this.overSize = const [],
    this.pastCap = 0,
  });

  /// What confirmation takes.
  final StagedShare share;

  /// The names of the items that are not a photo or video and were left out.
  final List<String> unsupported;

  /// The names of the items the provider said nothing of the type of, left out without claiming
  /// anything about them.
  final List<String> unidentified;

  /// The names of the items that could not be read; an item the intent named no address for is
  /// called "Unnamed item".
  final List<String> unreadable;

  /// The names of the items whose provider said nothing for longer than its limit (design D15):
  /// left out, and not called bad files; an item whose name could not be asked is "Unnamed item".
  final List<String> tooSlow;

  /// The names of the items left out because the phone has no room for them.
  final List<String> noSpace;

  /// The names of the items left out because one share may not hold more bytes.
  final List<String> overSize;

  /// How many items the platform cut at its own cap before any was described.
  final int pastCap;

  /// What staging did.
  ShareStaged get result => share.result;

  /// The generation the check was made under.
  int get generation => share.generation;
}

/// The staging cap is reached: nothing was staged.
final class StageFull extends StageOutcome {
  /// Refused while [waiting] items hold the cap.
  const StageFull(this.waiting);

  /// The names of the waiting items.
  final List<String> waiting;
}

/// The share was not eligible: no file was opened and nothing was staged.
final class StageRefused extends StageOutcome {
  /// Refused for [reason]; [platformCode] is the platform's fixed code when it
  /// is what said no (`not_active`, `cancelled`, `busy`, ...).
  const StageRefused(this.reason, {this.platformCode, this.copiesStay = false});

  /// Cancelled while copying, and the copies could not be deleted: they stay until the next
  /// cleanup.
  final bool copiesStay;

  /// The cause.
  final Ineligible reason;

  /// The platform's fixed code, when the platform refused.
  final String? platformCode;
}

/// The result of the confirmation check.
sealed class ConfirmOutcome {
  const ConfirmOutcome();
}

/// The batch is confirmed for the household it was staged for.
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

/// The result of [ShareGate.discard].
sealed class DiscardOutcome {
  const DiscardOutcome();
}

/// The unconfirmed staging of the share was deleted.
final class Discarded extends DiscardOutcome {
  /// A deleted batch.
  const Discarded();
}

/// Nothing was deleted: the batch is not this share's unconfirmed instance
/// any more ([reason] says why).
final class DiscardRefused extends DiscardOutcome {
  /// Refused for [reason].
  const DiscardRefused(this.reason);

  /// The cause.
  final Ineligible reason;
}

/// The unconfirmed staging could not be deleted; a second call finds it again.
final class DiscardFailed extends DiscardOutcome {
  /// A failed deletion.
  const DiscardFailed();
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
  /// reading, no usable household on the batch): nothing adopted, nothing
  /// deleted.
  waiting,

  /// The batch, queue or area belong to another account or generation, or the
  /// handle is fenced or gone: nothing adopted, nothing deleted.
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
/// never adopts into a newer one (the queue's epoch and fence).
final class ShareGate {
  /// A gate for [area], asking [read]; [queue] is the handle of the same
  /// generation.
  ShareGate({
    required this.read,
    required this.area,
    this.queue,
    this.durable,
    @visibleForTesting this.afterFenceRead,
    @visibleForTesting this.afterStaging,
  });

  /// Test hook: runs right after the gate read the queue's fence.
  @visibleForTesting
  final Future<void> Function()? afterFenceRead;

  /// Test hook: runs between the staging call and the gate's look at the batch.
  @visibleForTesting
  final Future<void> Function()? afterStaging;

  /// Reads what the app knows now.
  final EligibilityReader read;

  /// This generation's staging.
  final StagingArea area;

  /// This generation's queue handle, when there is one.
  final ImportQueue? queue;

  /// The account's durable folder, when the gate runs under an import that owns the account
  /// ([ImportOwner]). A confirm holds the account's ownership while it decides, so no other engine
  /// takes the account and sweeps the batch between its look and its write, even when the session
  /// that made the gate has given the account up.
  final Directory? durable;

  // One decision at a time per batch, across every gate on the same area and the sweep.
  Future<T> _exclusive<T>(String batchId, Future<T> Function() body) =>
      area.exclusive(batchId, body);

  // Whether [q] is this area's own generation: the same server and account, the
  // epoch the area was built with, and not closed for the sign-out. Read
  // synchronously: a handle can move to another epoch (recoverAfterSignIn)
  // between two awaits.
  bool _sameGeneration(ImportQueue q) =>
      q.scope == area.scope && q.epoch == area.epoch && !q.isClosing;

  // Whether [q] may still make or decide anything for this area: it is the
  // area's generation, and the database fence says so too. Checked on both
  // sides of the awaited fence read, so a handle that recovered meanwhile (or
  // took the sign-out) is not taken for live.
  Future<bool> _liveQueue(ImportQueue q) async {
    if (!_sameGeneration(q)) return false;
    final fenced = await q.isFenced();
    await afterFenceRead?.call();
    return !fenced && _sameGeneration(q);
  }

  // Whether this generation may still make or decide anything. A gate without
  // a queue (the share extension) has nothing to ask.
  Future<bool> _live() async {
    final q = queue;
    return q == null || await _liveQueue(q);
  }

  Future<EligibilityRead> _ask() async {
    try {
      return await read();
    } on Object {
      return const SnapshotProblem(Ineligible.unavailable);
    }
  }

  /// Whether a share can be taken now, and for which accounts.
  Future<Eligibility> check() async => judge(await _ask());

  /// Stages the share for [account] as batch [batchId] after the check; no
  /// item is opened when the share is not eligible. The generation is the one
  /// the person saw in [check]. Before the first file is created and before
  /// every file after it the gate asks the queue's fence again, so an answer
  /// that arrives after another handle signed out recreates no staging.
  Future<StageOutcome> stage(
    String batchId,
    EligibleAccount account,
    int generation,
    List<IncomingItem> items, {
    List<String> waiting = const [],
  }) async {
    final checked = await _checkStage(account, generation);
    if (checked is StageRefused) return checked;
    final StagingResult result;
    try {
      result = await area.stageShare(
        batchId,
        items,
        waiting: waiting,
        mayCreate: _live,
      );
    } on StagingFenced {
      return const StageRefused(Ineligible.generationChanged);
    }
    return _bindStaged(batchId, account, checked as Eligible, result);
  }

  /// [stage] for a share the platform copies itself ([copy] writes each item's
  /// bytes, see [StagingArea.stageCopied]): the same check first (no call to
  /// [copy] when the share is not eligible), the same fence before every call,
  /// the same binding of the staged batch. A share that ended meanwhile stages
  /// nothing ([Ineligible.shareEnded]); a platform that failed throws
  /// [PlatformCopyFailed] after the batch was removed.
  Future<StageOutcome> stageNative(
    String batchId,
    EligibleAccount account,
    int generation,
    List<PlatformItem> items,
    Future<PlatformCopy> Function(PlatformCall call) copy, {
    List<String> waiting = const [],
  }) async {
    final checked = await _checkStage(account, generation);
    if (checked is StageRefused) return checked;
    final StagingResult result;
    try {
      result = await area.stageCopied(
        batchId,
        items,
        copy,
        waiting: waiting,
        mayCreate: _live,
      );
    } on StagingFenced {
      return const StageRefused(Ineligible.generationChanged);
    } on StagingCancelled catch (cancelled) {
      return StageRefused(
        Ineligible.shareEnded,
        copiesStay: cancelled.copiesStay,
      );
    }
    return _bindStaged(batchId, account, checked as Eligible, result);
  }

  /// Whether [account] may still stage at [generation] after something was
  /// awaited (the platform's permit, say): the checks made before the first
  /// call again, and this generation's fence. A [StageRefused] when not.
  Future<StageRefused?> stillEligible(
    EligibleAccount account,
    int generation,
  ) async {
    final checked = await _checkStage(account, generation);
    if (checked is StageRefused) return checked;
    if (!await _live()) return const StageRefused(Ineligible.generationChanged);
    return null;
  }

  // The check both ways of staging make before any file is created or opened:
  // a [StageRefused], or the [Eligible] answer the staging goes on under.
  Future<Object> _checkStage(EligibleAccount account, int generation) async {
    final eligibility = judge(await _ask());
    if (eligibility is NotEligible) return StageRefused(eligibility.reason);
    final ok = eligibility as Eligible;
    if (account.scope != area.scope) {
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
    return ok;
  }

  Future<StageOutcome> _bindStaged(
    String batchId,
    EligibleAccount account,
    Eligible ok,
    StagingResult result,
  ) async {
    if (result is ShareRefused) return StageFull(result.waiting);
    final made = result as ShareStaged;
    await afterStaging?.call();
    // The batch this call made, as it stands now. Gone, decided already, or
    // another instance of the id: not this call's to bind or delete.
    final StagingBatch? staged;
    try {
      staged = await area.batch(batchId);
    } on Object {
      return const StageRefused(Ineligible.generationChanged);
    }
    if (staged == null ||
        staged.manifest.phase != StagingPhase.unconfirmed ||
        staged.manifest.createdAt.millisecondsSinceEpoch !=
            made.createdAt?.millisecondsSinceEpoch) {
      return const StageRefused(Ineligible.generationChanged);
    }
    return Staged(
      StagedShare._(
        batchId,
        account,
        ok.generation,
        area.epoch,
        staged.manifest.owner,
        staged.manifest.createdAt,
        made,
      ),
    );
  }

  Ineligible? _failure(EligibilityRead read, StagedShare share) {
    if (read is SnapshotProblem) return read.reason;
    final view = read as EligibilityView;
    final account = share._account;
    if (!view.photosModuleOn) return Ineligible.moduleOff;
    final bound = [
      for (final a in view.accounts)
        if (a.hasHousehold) a,
    ];
    if (!bound.contains(account)) {
      return bound.any((a) => a.scope == account.scope) ||
              view.accounts.any((a) => a.scope == account.scope) ||
              view.unbound.contains(account.scope)
          ? Ineligible.householdChanged
          : Ineligible.signedOut;
    }
    return view.generation == share._generation
        ? null
        : Ineligible.generationChanged;
  }

  /// Checks the same things again when the person confirms, for what [share]
  /// was staged for and nothing else. On a pass the batch is confirmed for the
  /// household it was staged for; on a failure nothing is confirmed and the
  /// staged, not yet confirmed bytes are deleted at once.
  ///
  /// A [share] that is not this area's batch (another account, epoch or an
  /// instance of the id that was staged since) is refused as
  /// [Ineligible.stagedMismatch] and nothing is touched. Decisions on one batch
  /// are exclusive and compare the batch they act on: a late refusal finds a
  /// batch another call confirmed and deletes nothing; of two confirms one
  /// wins and the other is [Ineligible.alreadyDecided].
  Future<ConfirmOutcome> confirm(
    StagedShare share, {
    ConfirmedChoices? choices,
  }) async {
    final read = await _ask();
    return _exclusive(share.batchId, () async {
      final folder = durable;
      if (folder == null) return _confirmHeld(share, read, choices);
      final ImportOwnership? owner;
      // Another engine that owns the account, or an owner that cannot be opened: nothing is
      // decided here and nothing is deleted. A share that is no longer eligible (its session
      // ended, which is how another engine got the account) is told why, so its sheet ends; one
      // that still is can be added again.
      ConfirmRefused notDecided() => ConfirmRefused(
        _failure(read, share) ?? Ineligible.unavailable,
        deleted: false,
      );
      try {
        owner = ImportOwner.tryAcquire(folder);
      } on Object {
        return notDecided();
      }
      if (owner == null) return notDecided();
      try {
        return await _confirmHeld(share, read, choices);
      } finally {
        owner.release();
      }
    });
  }

  Future<ConfirmOutcome> _confirmHeld(
    StagedShare share,
    EligibilityRead read,
    ConfirmedChoices? choices,
  ) async {
    if (share._account.scope != area.scope || share._epoch != area.epoch) {
      return const ConfirmRefused(Ineligible.stagedMismatch, deleted: false);
    }
    final StagingBatch? staged;
    try {
      staged = await area.batch(share.batchId);
    } on Object {
      return const ConfirmRefused(Ineligible.unavailable, deleted: false);
    }
    if (staged == null) {
      return const ConfirmRefused(Ineligible.unavailable, deleted: false);
    }
    final manifest = staged.manifest;
    if (manifest.owner != share._owner ||
        manifest.createdAt != share._createdAt) {
      return const ConfirmRefused(Ineligible.stagedMismatch, deleted: false);
    }
    if (manifest.phase != StagingPhase.unconfirmed) {
      return ConfirmRefused(
        manifest.phase == StagingPhase.staging
            ? Ineligible.unavailable
            : Ineligible.alreadyDecided,
        deleted: false,
      );
    }
    final reason = _failure(read, share);
    if (!await _live()) {
      // The sign-out of this generation owns the cleanup.
      return ConfirmRefused(
        reason ?? Ineligible.generationChanged,
        deleted: false,
      );
    }
    if (reason != null) {
      return ConfirmRefused(reason, deleted: await _deleteUnconfirmed(staged));
    }
    try {
      await staged.confirm(
        householdId: share._account.household,
        choices: choices,
      );
    } on StagingChoiceRefused catch (refused) {
      // Nothing was written: the share stays staged for a corrected choice.
      return ConfirmRefused(
        refused.fault == ChoiceFault.stale
            ? Ineligible.choiceStale
            : Ineligible.choiceInvalid,
        deleted: false,
      );
    } on StateError {
      return const ConfirmRefused(Ineligible.unavailable, deleted: false);
    }
    return const Confirmed();
  }

  /// Deletes the unconfirmed staging of [share] (the person closed the sheet),
  /// and only that: a batch that is not this area's, a confirmed or adopted
  /// one, and another instance of the id (staged since) are refused and kept.
  /// It is exclusive with [confirm] on the same batch, so of the two exactly
  /// one takes effect.
  Future<DiscardOutcome> discard(StagedShare share) =>
      _exclusive(share.batchId, () async {
        if (share._account.scope != area.scope || share._epoch != area.epoch) {
          return const DiscardRefused(Ineligible.stagedMismatch);
        }
        final StagingBatch? staged;
        try {
          staged = await area.batch(share.batchId);
        } on Object {
          return const DiscardFailed();
        }
        if (staged == null) {
          return const DiscardRefused(Ineligible.unavailable);
        }
        final manifest = staged.manifest;
        if (manifest.owner != share._owner ||
            manifest.createdAt != share._createdAt) {
          return const DiscardRefused(Ineligible.stagedMismatch);
        }
        if (manifest.phase != StagingPhase.unconfirmed) {
          return DiscardRefused(
            manifest.phase == StagingPhase.staging
                ? Ineligible.unavailable
                : Ineligible.alreadyDecided,
          );
        }
        // The sign-out of this generation owns the cleanup.
        if (!await _live()) {
          return const DiscardRefused(Ineligible.generationChanged);
        }
        return await _deleteUnconfirmed(staged)
            ? const Discarded()
            : const DiscardFailed();
      });

  // The unconfirmed instance the caller evaluated, in this generation's own
  // directory: a late answer cannot reach a confirmed batch or a newer
  // session's bytes. Called with the batch's decision lock held.
  Future<bool> _deleteUnconfirmed(StagingBatch staged) async {
    try {
      await area.deleteBatch(staged.manifest.batchId);
      return true;
    } on Object {
      return false;
    }
  }

  /// Adopts the confirmed batch [batchId] into [queue] by the rules of D14:
  /// an explicitly signed-out account loses it; another household parks it
  /// (adopted for the household it was confirmed in, never deleted); an
  /// account the app cannot place waits.
  ///
  /// A queue of another server or account, of another epoch, or one whose
  /// handle is fenced is refused as [Adoption.stale] before anything is read,
  /// deleted or adopted.
  Future<Adoption> adopt(String batchId, ImportQueue queue) async {
    if (!_sameGeneration(queue)) return Adoption.stale;
    final read = await _ask();
    return _exclusive(batchId, () async {
      // The answer may have taken a while: the handle may have recovered onto
      // another epoch since the first look.
      if (!_sameGeneration(queue)) return Adoption.stale;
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
      // A queue that went away since the first look (the account signed out
      // through another handle) decides nothing.
      if (!await _liveQueue(queue)) return Adoption.stale;
      if (read.signedOut.contains(scope)) {
        await area.deleteBatch(batchId);
        return Adoption.deleted;
      }
      final household = manifest.householdId;
      if (household == null || household.trim().isEmpty) {
        return Adoption.waiting;
      }
      final bound = [
        for (final a in read.accounts)
          if (a.scope == scope && a.hasHousehold) a,
      ];
      if (bound.isEmpty && !read.unbound.contains(scope)) {
        if (!read.accounts.any((a) => a.scope == scope)) {
          return Adoption.waiting;
        }
      }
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
      return bound.any((a) => a.household == household)
          ? Adoption.adopted
          : Adoption.parked;
    });
  }
}
