import 'package:flutter/foundation.dart';

/// Why a sign-out was begun. Never read back from a mutable per-account slot: the attempt that
/// carries it is the one the sign-out runs under.
enum SignOutCause {
  /// The person chose to sign out: what the account staged for import is owed to deletion.
  explicit,

  /// The server refused the session (401): the import work is kept, and resumes only after a
  /// genuine new sign-in of the same account.
  authFailure,
}

/// What is known about how one attempt ended.
enum SignOutAttemptOutcome {
  /// Begun, no outcome recorded (the app may have closed in the middle).
  begun,

  /// The secret is gone and the local sign-out finished (or finished except for a record or a
  /// cache): the import cleanup of an explicit one is owed until acknowledged.
  completed,

  /// Nothing was signed out and the account is signed in as before: no cleanup is owed.
  rolledBack,

  /// The sign-out stopped part way (the secret could not be removed, or an unexpected failure).
  partial,
}

/// An entry that cannot be tied to one account (a damaged ledger) carries this key and applies to
/// every account; it is acknowledged per account, never for all at once.
const damagedLedgerAccount = '';

/// One sign-out attempt, as the selection file records it. It is bound to the EXACT attempt (its
/// own [attemptId]) and to the account it was begun for; the in-process session it ran under is
/// carried in memory by the app, never here.
@immutable
class SignOutAttempt {
  /// An attempt.
  const SignOutAttempt({
    required this.attemptId,
    required this.accountKey,
    required this.server,
    this.cause,
    this.outcome = SignOutAttemptOutcome.begun,
    this.acknowledged = false,
    this.acknowledgedAccounts = const {},
    this.endedSignIn,
  });

  /// The attempt's own identity.
  final String attemptId;

  /// The account the attempt was begun for ([damagedLedgerAccount] for a damaged entry).
  final String accountKey;

  /// The canonical origin of its server.
  final String server;

  /// Why it was begun; null for history that does not say (an older file, a damaged entry).
  final SignOutCause? cause;

  /// How it ended, as far as is known.
  final SignOutAttemptOutcome outcome;

  /// The import cleanup of THIS attempt is acknowledged (an explicit one), or the attempt was
  /// released by a genuine new sign-in (an authentication failure), or it needs neither.
  final bool acknowledged;

  /// For a damaged entry only: the accounts that acknowledged it.
  final Set<String> acknowledgedAccounts;

  /// What the iPhone Share extension calls the sign-in this attempt ended (the published form of
  /// `AccountRecord.signInId`); null when the attempt did not record one. Read only for an explicit
  /// attempt: a share the extension confirmed under it is never taken for the account.
  final String? endedSignIn;

  /// Whether nothing is owed for [forAccount] because of this attempt.
  bool resolvedFor(String forAccount) =>
      outcome == SignOutAttemptOutcome.rolledBack ||
      acknowledged ||
      (accountKey == damagedLedgerAccount &&
          acknowledgedAccounts.contains(forAccount));

  /// Whether this entry speaks for [forAccount].
  bool concerns(String forAccount) =>
      accountKey == forAccount || accountKey == damagedLedgerAccount;

  /// A copy with another outcome or acknowledgement.
  SignOutAttempt copyWith({
    SignOutAttemptOutcome? outcome,
    bool? acknowledged,
    Set<String>? acknowledgedAccounts,
  }) => SignOutAttempt(
    attemptId: attemptId,
    accountKey: accountKey,
    server: server,
    cause: cause,
    outcome: outcome ?? this.outcome,
    acknowledged: acknowledged ?? this.acknowledged,
    acknowledgedAccounts: acknowledgedAccounts ?? this.acknowledgedAccounts,
    endedSignIn: endedSignIn,
  );

  /// The JSON the file keeps. Unknown keys of a newer build are ignored on read.
  Map<String, Object?> toJson() => {
    'attemptId': attemptId,
    'accountKey': accountKey,
    'server': server,
    if (cause != null) 'cause': cause!.name,
    'outcome': outcome.name,
    if (acknowledged) 'acknowledged': true,
    if (acknowledgedAccounts.isNotEmpty)
      'acknowledgedAccounts': acknowledgedAccounts.toList()..sort(),
    if (endedSignIn != null) 'endedSignIn': endedSignIn,
  };

  /// Reads one entry. An entry that cannot be read is not dropped (that would erase what it
  /// owed): it becomes an unresolved entry of unknown cause, for every account when even its
  /// account is unknown.
  static SignOutAttempt fromJson(Object? value, {required int position}) {
    final Map<Object?, Object?> raw = value is Map ? value : const {};
    final id = raw['attemptId'];
    final key = raw['accountKey'];
    final server = raw['server'];
    // A missing or unrecognised cause is an unknown cause (null), which the gate treats as
    // ambiguous; it does not make the entry unreadable.
    final cause = SignOutCause.values.where((c) => c.name == raw['cause']);
    final outcome = SignOutAttemptOutcome.values.where(
      (o) => o.name == raw['outcome'],
    );
    final accounts = raw['acknowledgedAccounts'];
    final acknowledgedAccounts = accounts is List
        ? {
            for (final a in accounts)
              if (a is String && a.isNotEmpty) a,
          }
        : const <String>{};
    final valid =
        id is String &&
        id.isNotEmpty &&
        key is String &&
        key.isNotEmpty &&
        server is String &&
        outcome.isNotEmpty;
    if (!valid) {
      return SignOutAttempt(
        attemptId: id is String && id.isNotEmpty
            ? id
            : 'damaged-entry-$position',
        accountKey: key is String && key.isNotEmpty
            ? key
            : damagedLedgerAccount,
        server: server is String ? server : '',
        acknowledged: raw['acknowledged'] == true,
        acknowledgedAccounts: acknowledgedAccounts,
      );
    }
    return SignOutAttempt(
      attemptId: id,
      accountKey: key,
      server: server,
      cause: cause.isEmpty ? null : cause.first,
      outcome: outcome.first,
      acknowledged: raw['acknowledged'] == true,
      acknowledgedAccounts: acknowledgedAccounts,
      endedSignIn: switch (raw['endedSignIn']) {
        final String hash when hash.isNotEmpty => hash,
        _ => null,
      },
    );
  }

  @override
  bool operator ==(Object other) =>
      other is SignOutAttempt &&
      other.attemptId == attemptId &&
      other.accountKey == accountKey &&
      other.server == server &&
      other.cause == cause &&
      other.outcome == outcome &&
      other.acknowledged == acknowledged &&
      other.endedSignIn == endedSignIn &&
      setEquals(other.acknowledgedAccounts, acknowledgedAccounts);

  @override
  int get hashCode => Object.hash(
    attemptId,
    accountKey,
    server,
    cause,
    outcome,
    acknowledged,
    endedSignIn,
    Object.hashAll(acknowledgedAccounts.toList()..sort()),
  );
}

/// What the import may do for one account, from the ledger and what is on disk.
enum ImportGate {
  /// Nothing is owed and nothing is waiting: imports may open, resume and share.
  clean,

  /// Something is recorded, but the account has no import data at all (no queue, no staged
  /// bytes, no marker): there is nothing to clean or to keep, so the entries are settled.
  settle,

  /// An explicit sign-out completed and its cleanup is not acknowledged: clean up first, then
  /// acknowledge, then new work.
  owedExplicit,

  /// A server refusal signed the account out: the work is kept, sends nothing, and resumes only
  /// after a genuine new sign-in of the same account.
  waitForSignIn,

  /// What happened is not known (an explicit attempt with no definite outcome, an unknown
  /// cause, history that cannot be read) while data exists: no writer, no send, no deletion.
  ambiguous,

  /// Another isolate or process owns the account's import now (see `ImportOwner`): nothing was
  /// read, written, fenced or deleted, and the gate is asked again later.
  ownedElsewhere,
}

/// The gate for an account whose entries are [attempts] (the ones that concern it, plus its
/// unknown history), given whether it has any import [hasData].
///
/// An explicit completed sign-out whose cleanup is not acknowledged outranks everything else: its
/// cleanup removes the account's whole import folder, which also settles what older entries left
/// unknown. A later authentication failure or rollback never changes that.
ImportGate evaluateImportGate(
  String accountKey,
  Iterable<SignOutAttempt> attempts, {
  required bool hasData,
}) {
  final open = [
    for (final a in attempts)
      if (a.concerns(accountKey) && !a.resolvedFor(accountKey)) a,
  ];
  if (open.isEmpty) return ImportGate.clean;
  if (!hasData) return ImportGate.settle;
  if (open.any(
    (a) =>
        a.cause == SignOutCause.explicit &&
        a.outcome == SignOutAttemptOutcome.completed,
  )) {
    return ImportGate.owedExplicit;
  }
  if (open.any((a) => a.cause != SignOutCause.authFailure)) {
    return ImportGate.ambiguous;
  }
  return ImportGate.waitForSignIn;
}

/// What the ledger says about one account's import, and the attempts that say it.
final class ImportGateRead {
  /// A reading: [gate], from the open entries [attemptIds].
  const ImportGateRead(
    this.gate,
    this.attemptIds, {
    this.endedSignIns = const {},
  });

  /// What the import may do.
  final ImportGate gate;

  /// The entries that are not resolved for the account (what a cleanup acknowledges).
  final Set<String> attemptIds;

  /// The sign-ins an explicit sign-out of the account ended, as the extension names them, for as
  /// long as the ledger keeps those entries (resolved or not).
  final Set<String> endedSignIns;
}

/// The sign-out ledger as the import sees it: one question, and the one acknowledgement.
abstract interface class ImportGateLedger {
  /// What the account's import may do, given whether it has any import data. A ledger that cannot
  /// be read rejects; a caller never takes that for "nothing is owed".
  Future<ImportGateRead> read(String accountKey, {required bool hasData});

  /// Acknowledges the import cleanup of [attemptIds] for [accountKey], durably. It rejects when
  /// it cannot be stored: nothing is acknowledged then.
  Future<void> acknowledge(String accountKey, Set<String> attemptIds);

  /// Settles an ambiguous account as ONE step against every other writer of the ledger: it
  /// re-reads the ledger, requires the account's gate to still be ambiguous (or clean, when
  /// [shown] is empty: a marker no entry explains) and its open entries to be exactly [shown],
  /// runs [detach], and only then acknowledges [shown]. A sign-out another engine begins cannot
  /// land between the check and the acknowledgement; it waits, and its entry is never
  /// acknowledged by this. [detach] must be quick (another engine waits for it) and is the only
  /// destructive step. It rejects when the ledger cannot be read or locked; nothing is run then.
  Future<ImportSettled> settleExactly(
    String accountKey,
    Set<String> shown, {
    required Future<void> Function() detach,
  });
}

/// How [ImportGateLedger.settleExactly] ended.
enum ImportSettled {
  /// [shown] was acknowledged after the detach.
  settled,

  /// The ledger no longer says what the person was shown: nothing ran and nothing changed.
  changed,

  /// The detach failed: nothing was acknowledged.
  detachFailed,

  /// The detach ran, and acknowledging could not be stored: the account has no import data left
  /// to hold the entries open, so the next gate settles them.
  acknowledgeFailed,
}
