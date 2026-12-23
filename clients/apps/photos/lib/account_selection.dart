import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:stube_core/stube_core.dart';

import 'sign_out_ledger.dart';
import 'sqlite_lock.dart';

/// Which account the app opens, and which server the person chose to follow but has not signed in
/// to yet. Neither is a secret: this is a key and an origin.
@immutable
class Selection {
  /// Creates a selection.
  const Selection({
    this.account,
    this.pendingServer,
    this.signOutRecovery,
    this.suppressedAccounts = const {},
    this.authenticatedAccounts = const {},
    this.revokedAccounts = const {},
    this.signOutFences = const {},
    this.signOutAttempts = const {},
  });

  /// Nothing chosen: the app falls back to its default order.
  static const none = Selection();

  /// The account key the app opens, when it still works.
  final String? account;

  /// The canonical origin of a server the person chose to follow and has not signed in to.
  final String? pendingServer;

  @override
  bool operator ==(Object other) =>
      other is Selection &&
      other.account == account &&
      other.pendingServer == pendingServer &&
      other.signOutRecovery == signOutRecovery &&
      setEquals(other.suppressedAccounts, suppressedAccounts) &&
      setEquals(other.authenticatedAccounts, authenticatedAccounts) &&
      setEquals(other.revokedAccounts, revokedAccounts) &&
      mapEquals(other.signOutFences, signOutFences) &&
      mapEquals(other.signOutAttempts, signOutAttempts);

  @override
  int get hashCode => Object.hash(
    account,
    pendingServer,
    signOutRecovery,
    Object.hashAll(suppressedAccounts.toList()..sort()),
    Object.hashAll(authenticatedAccounts.toList()..sort()),
    Object.hashAll(revokedAccounts.toList()..sort()),
    Object.hashAll([
      for (final key in signOutFences.keys.toList()..sort())
        Object.hash(key, signOutFences[key]),
    ]),
    Object.hashAll([
      for (final key in signOutAttempts.keys.toList()..sort())
        Object.hash(key, signOutAttempts[key]),
    ]),
  );

  /// A confirmed sign-out's durable instruction to require an explicit next choice.
  final SignOutRecovery? signOutRecovery;

  /// Accounts whose server revoked access but whose local sign-out cleanup was incomplete.
  final Set<String> suppressedAccounts;

  /// Accounts successfully authenticated since their most recent sign-out intent.
  final Set<String> authenticatedAccounts;

  /// Accounts with a confirmed server revocation, even if a newer chooser owns the marker.
  final Set<String> revokedAccounts;

  /// Latest sign-out attempt ID for each account, retained when another account replaces the
  /// single recovery marker so delayed authentication releases cannot outrun newer intent.
  final Map<String, String> signOutFences;

  /// Every sign-out attempt still relevant, by attempt ID: the exact attempt, why it was begun,
  /// how it ended and whether its import cleanup was acknowledged. An entry stays until nothing is
  /// owed for it; a later attempt for the same account never replaces or erases an earlier one.
  final Map<String, SignOutAttempt> signOutAttempts;
}

/// A durable, non-secret sign-out route. The origin is canonical and the key scopes it to one
/// account; neither value is used as a credential.
@immutable
class SignOutRecovery {
  /// Creates a recovery route.
  const SignOutRecovery({
    required this.accountKey,
    required this.server,
    this.status = SignOutRecoveryStatus.pending,
    this.attemptId,
  });

  /// Internal account key of the session that was explicitly signed out.
  final String accountKey;

  /// Canonical origin used to offer sign-in again.
  final String server;

  /// The last safely persisted outcome.
  final SignOutRecoveryStatus status;

  /// Unique identity for this intent, preventing a same-account retry from matching stale work.
  final String? attemptId;

  @override
  bool operator ==(Object other) =>
      other is SignOutRecovery &&
      other.accountKey == accountKey &&
      other.server == server &&
      other.status == status &&
      other.attemptId == attemptId;

  @override
  int get hashCode => Object.hash(accountKey, server, status, attemptId);
}

/// A bounded handle for rolling back a sign-out that did not reach cleanup.
///
/// It carries only the attempt marker and the prior marker, never a selection snapshot. A rollback
/// applies only while [marker] is still the current marker.
@immutable
class SignOutRecoveryAttempt {
  /// Creates an attempt handle.
  const SignOutRecoveryAttempt._({
    required this.marker,
    required this.previous,
    required this.cause,
  });

  /// Why this sign-out was begun; it travels with the attempt, never through the account key.
  final SignOutCause cause;

  /// The attempt's own identity.
  String get attemptId => marker.attemptId!;

  /// The marker persisted for this sign-out attempt.
  final SignOutRecovery marker;

  /// The previous recovery marker to restore after a safe no-op.
  final SignOutRecovery? previous;
}

/// Non-secret sign-out outcome kept for truthful recovery after relaunch.
enum SignOutRecoveryStatus {
  /// Cleanup may be in flight or the app may have closed before recording its result.
  pending,

  /// Local sign-out completed.
  completed,

  /// Local sign-out completed without server revocation confirmation.
  revocationUnconfirmed,

  /// An unexpected failure left cleanup progress uncertain.
  interrupted,

  /// The account may still have a live secret and can be retried.
  secret,

  /// The server revoked the secret but local deletion failed.
  revokedSecret,

  /// The secret is gone but the account record could not be removed.
  record,

  /// The secret and record are gone but cache deletion was incomplete.
  cache,
}

/// Whether an interrupted sign-out could still leave a usable local session.
bool needsReauthentication(SignOutRecoveryStatus status) =>
    status == SignOutRecoveryStatus.pending ||
    status == SignOutRecoveryStatus.interrupted ||
    status == SignOutRecoveryStatus.revokedSecret;

/// A selection could not be saved. It carries no path and no cause, so it is safe to log.
class SelectionWriteException implements Exception {
  /// Creates the failure.
  const SelectionWriteException();

  @override
  String toString() => 'SelectionWriteException';
}

/// The selection file cannot be read right now, so a change would have to guess what it holds
/// and could overwrite a saved account. Nothing was written. It carries no path or cause.
class SelectionUnavailable implements Exception {
  /// Creates the failure.
  const SelectionUnavailable();

  @override
  String toString() => 'SelectionUnavailable';
}

/// A genuine sign-in whose write did not happen, kept in this isolate until a later write of the
/// same file takes it over (isolate-local: nothing here reaches another process).
class _PendingAuthenticationRelease {
  const _PendingAuthenticationRelease(
    this.accountKey,
    this.intentFence,
    this.observedRecovery, {
    this.observedFailures = const {},
    this.adopts = true,
  });

  final String accountKey;
  final String? intentFence;
  final SignOutRecovery? observedRecovery;

  /// The ids of the authentication failures the sign-in followed, exactly as observed when it
  /// happened. Only these are released when the write is taken over, never the account's others.
  final Set<String> observedFailures;

  /// Whether the sign-in also adopts the account (releases its suppression); false when it only
  /// owes the release of [observedFailures].
  final bool adopts;
}

/// Whether [value] is a canonical origin: an http(s) address with a host and nothing after it,
/// spelled as [canonicalOrigin] spells it.
bool isCanonicalOrigin(String value) {
  final uri = Uri.tryParse(value);
  if (uri == null ||
      !(uri.scheme == 'http' || uri.scheme == 'https') ||
      uri.host.isEmpty) {
    return false;
  }
  return canonicalOrigin(uri).toString() == value;
}

/// Writes [contents] to [file] through a uniquely named temporary file next to it that is flushed
/// and renamed over it; a failure removes the temporary file and leaves [file] as it was.
///
/// This mirrors stube_core's `writeFileAtomically`, which the package does not export; promoting
/// it is a separate follow-up in the SDK.
Future<void> writeSelectionFile(File file, String contents) async {
  final random = Random.secure();
  final suffix = [
    for (var i = 0; i < 8; i++)
      random.nextInt(256).toRadixString(16).padLeft(2, '0'),
  ].join();
  final temp = File('${file.path}.$suffix.tmp');
  var renamed = false;
  try {
    final handle = await temp.open(mode: FileMode.writeOnly);
    try {
      await handle.writeString(contents);
      await handle.flush();
    } finally {
      await handle.close();
    }
    await temp.rename(file.path);
    renamed = true;
  } finally {
    if (!renamed && await temp.exists()) {
      await temp.delete();
    }
  }
}

/// The file next to the selection file that its writers lock (see `AccountSelection`).
const _selectionLockFileName = 'selection.lock';

/// The selection file in the granted accounts folder.
///
/// It exists only over a granted folder: the app builds it from the grant, so a refused grant
/// never reads or writes it. Every read and every change runs in one queue, in call order, and a
/// change is a function of the state when its turn comes, never of the state when it was asked
/// for. The state in memory changes only after a write succeeded. A file that cannot be used
/// reads as nothing chosen, and each cause is logged once as a code with no path or value in it.
class AccountSelection implements ImportGateLedger {
  /// Creates the store over [file]; [log] takes a code and is called once per code. A test passes
  /// [writeFile] to make a write fail or to watch it, and [readFile] to make a read fail.
  AccountSelection(
    this.file, {
    void Function(String code)? log,
    Future<void> Function(File file, String contents)? writeFile,
    Future<String> Function(File file)? readFile,
    this.afterWrite,
    @visibleForTesting String Function()? newAttemptId,
    @visibleForTesting this.lockPatience = const Duration(seconds: 2),
  }) : _newId = newAttemptId,
       _log = log ?? ((code) => debugPrint('photos.selection:$code')),
       _writeFile = writeFile ?? writeSelectionFile,
       _readFile = readFile ?? ((file) => file.readAsString());

  /// The selection file.
  final File file;

  final String Function()? _newId;
  final void Function(String code) _log;
  final Future<void> Function(File file, String contents) _writeFile;
  final Future<String> Function(File file) _readFile;

  /// How long a change waits for the other engine to let go of the file's lock.
  final Duration lockPatience;

  /// Test hook called after the file-scoped transaction has been released.
  @visibleForTesting
  final Future<void> Function(File file, String contents)? afterWrite;
  static final _fileTails = <String, Future<void>>{};
  static final _pendingAuthenticationReleases =
      <String, Map<String, List<_PendingAuthenticationRelease>>>{};
  final _logged = <String>{};
  Future<void> _queue = Future<void>.value();
  var _loaded = false;
  Selection _current = Selection.none;
  Selection? _lastReadable;
  var _ledgerDamaged = false;

  /// Reports whether a later change can safely preserve the stored choice.
  Future<bool> ensureReadable() => load().then((_) => _loaded);

  /// What was last read or written in this run.
  Selection get current => _current;

  /// Whether a file or genuine first-run absence was read successfully.
  bool get hasLoaded => _loaded;

  void _note(String code) {
    if (_logged.add(code)) {
      try {
        _log(code);
      } on Object {
        // A logger that fails must never stop the selection from being read or changed.
      }
    }
  }

  Future<T> _enqueue<T>(Future<T> Function() run) {
    final result = _queue.then((_) => run());
    _queue = result.then((_) {}, onError: (_) {});
    return result;
  }

  /// Serializes transactions on the file: by absolute path inside this isolate (replacement app
  /// roots included), then by the file's lock across isolates and processes, because an app
  /// process can run two Flutter engines and each would otherwise reread, compare and write over
  /// the other's change. The short critical section contains only reread, comparison and durable
  /// write; post-write observers run after it has been released.
  ///
  /// Lock order: a caller that holds the import owner (`ImportOwner`) may come here, and nothing
  /// inside [run] takes it, so the two never wait on each other.
  ///
  /// A lock that stays busy for [lockPatience] or cannot be used at all fails the change with
  /// [SelectionUnavailable] before anything is read or written; there is never an unlocked write.
  /// [onLockFailure] runs once, and only then (not for a failure inside [run]): what a change
  /// remembers when the file cannot be read, it remembers when the file cannot be locked.
  Future<T> _withFileLock<T>(
    Future<T> Function() run, {
    void Function()? onLockFailure,
  }) {
    final path = file.absolute.path;
    final previous = _fileTails[path] ?? Future<void>.value();
    final release = Completer<void>();
    final tail = release.future;
    _fileTails[path] = tail;
    return () async {
      await previous;
      try {
        final SqliteLock held;
        try {
          held = await _takeProcessLock();
        } on SelectionUnavailable {
          onLockFailure?.call();
          rethrow;
        }
        try {
          return await run();
        } finally {
          held.release();
        }
      } finally {
        release.complete();
        if (identical(_fileTails[path], tail)) {
          _fileTails.removeWhere((key, _) => key == path);
        }
      }
    }();
  }

  /// The lock on `selection.lock` beside the file. It waits without blocking this isolate: the
  /// other engine's holder is usually a few milliseconds from done.
  Future<SqliteLock> _takeProcessLock() async {
    final path = '${file.parent.path}/$_selectionLockFileName';
    final waited = Stopwatch()..start();
    while (true) {
      final SqliteLock? lock;
      try {
        lock = SqliteLock.tryTake(path, wait: Duration.zero);
      } on Object {
        _note('lock-unusable');
        throw const SelectionUnavailable();
      }
      if (lock != null) return lock;
      if (waited.elapsed >= lockPatience) {
        _note('lock-busy');
        throw const SelectionUnavailable();
      }
      await Future<void>.delayed(const Duration(milliseconds: 15));
    }
  }

  /// Reads the file once every earlier change is written. A missing file is nothing chosen; an
  /// unusable one is the same, said once in the log.
  Future<Selection> load() => _enqueue(_read);

  /// A missing or invalid file is read, as nothing chosen, and may be written over. A file that
  /// could not be read at all (an I/O error) is not: the store stays not loaded, so a change
  /// reads it again first and is refused while it still cannot be read.
  Future<Selection> _read() async {
    final String text;
    try {
      text = await _readFile(file);
    } on PathNotFoundException {
      _loaded = true;
      return _lastReadable = _current = Selection.none;
    } on FormatException {
      _loaded = true;
      _ledgerDamaged = true;
      _note('selection_invalid');
      return _lastReadable = _current = Selection.none;
    } on Object {
      _loaded = false;
      _note('selection_unreadable');
      return _current = Selection.none;
    }
    _loaded = true;
    final Object? decoded;
    try {
      decoded = jsonDecode(text);
    } on FormatException {
      _ledgerDamaged = true;
      _note('selection_invalid');
      return _lastReadable = _current = Selection.none;
    }
    if (decoded is! Map<String, dynamic>) {
      _ledgerDamaged = true;
      _note('selection_invalid');
      return _lastReadable = _current = Selection.none;
    }
    _ledgerDamaged = false;
    final recovery = _recovery(decoded['signOutRecovery']);
    final signOutFences = _signOutFences(decoded['signOutFences']);
    if (recovery?.attemptId case final attemptId?) {
      signOutFences.putIfAbsent(recovery!.accountKey, () => attemptId);
    }
    // Every id the file names, once the whole file is read: nothing made up takes one of them.
    // The marker's id counts even when its account already has a fence of another id.
    final reserved = <String>{
      _damagedEntry.attemptId,
      ...signOutFences.values,
      ?recovery?.attemptId,
    };
    final signOutAttempts = {
      ..._attempts(decoded['signOutAttempts'], reserved: reserved),
    };
    _separateFences(signOutFences, signOutAttempts, recovery, reserved);
    _recordLegacyMarker(signOutFences, signOutAttempts, recovery, reserved);
    return _lastReadable = _current = Selection(
      account: _field(decoded['account'], 'selection_account_invalid', (v) {
        return v.trim().isNotEmpty;
      }),
      pendingServer: _field(
        decoded['pendingServer'],
        'selection_pending_invalid',
        isCanonicalOrigin,
      ),
      signOutRecovery: recovery,
      suppressedAccounts: _suppressed(decoded['suppressedAccounts']),
      authenticatedAccounts: _accountKeys(
        decoded['authenticatedAccounts'],
        'selection_authenticated_invalid',
      ),
      revokedAccounts: _accountKeys(
        decoded['revokedAccounts'],
        'selection_revoked_invalid',
      ),
      signOutFences: signOutFences,
      signOutAttempts: signOutAttempts,
    );
  }

  // An attempt id belongs to one account, and so does the fence that points at it: the ledger names
  // an attempt by its id alone, so an entry of that id, or another account's fence of it, would let
  // one account's entry or acknowledgement stand for the history of another. The app writes a fresh
  // id per attempt, so only a file edited by hand or damaged breaks this. A fence is explained by
  // an entry of the same account only (a wildcard entry speaks for every account). The account an
  // id belongs to keeps it: the one an entry names, else (no entry, several holders) the one whose
  // recovery marker carries it, else the first by key. Every other holder, and every holder of an
  // id an entry of an unrelated account carries, gets an id of its own, made up from the old one
  // and free of every id in use. The same file always reads the same.
  void _separateFences(
    Map<String, String> fences,
    Map<String, SignOutAttempt> attempts,
    SignOutRecovery? recovery,
    Set<String> reserved,
  ) {
    final holders = <String, List<String>>{};
    for (final e in fences.entries) {
      (holders[e.value] ??= []).add(e.key);
    }
    var separated = false;
    for (final id in holders.keys.toList()..sort()) {
      final accounts = holders[id]!..sort();
      final entry = attempts[id];
      final String? owner;
      if (entry == null) {
        if (accounts.length < 2) continue;
        owner =
            recovery?.attemptId == id && accounts.contains(recovery!.accountKey)
            ? recovery.accountKey
            : accounts.first;
      } else if (entry.accountKey == damagedLedgerAccount) {
        continue;
      } else {
        owner = accounts.contains(entry.accountKey) ? entry.accountKey : null;
      }
      for (final account in accounts) {
        if (account == owner) continue;
        var name = 'fence-$id-$account';
        for (var n = 2; reserved.contains(name); n++) {
          name = 'fence-$id-$account#$n';
        }
        reserved.add(name);
        fences[account] = name;
        separated = true;
      }
    }
    if (separated) _note('selection_sign_out_fences_shared');
  }

  // A recovery marker of an older build carries no attempt id, so no fence points at it and nothing
  // in the ledger records it: it would read as clean, and the next attempt would replace it
  // unrecorded. It is history that nothing explains, so it becomes an unresolved entry of unknown
  // cause for its account, and the account's fence points at it (which also keeps it once it is
  // settled, so that a file that still carries the marker does not bring it back). It is made up
  // from the account alone, free of every id the file uses, so the same file reads the same.
  void _recordLegacyMarker(
    Map<String, String> fences,
    Map<String, SignOutAttempt> attempts,
    SignOutRecovery? recovery,
    Set<String> reserved,
  ) {
    if (recovery == null ||
        recovery.attemptId != null ||
        fences.containsKey(recovery.accountKey)) {
      return;
    }
    var name = 'marker-${recovery.accountKey}';
    for (var n = 2; reserved.contains(name); n++) {
      name = 'marker-${recovery.accountKey}#$n';
    }
    reserved.add(name);
    fences[recovery.accountKey] = name;
    attempts[name] = SignOutAttempt(
      attemptId: name,
      accountKey: recovery.accountKey,
      server: recovery.server,
    );
  }

  // The ledger of attempts. A value that cannot be read is never dropped: that would erase what
  // an attempt owed. It stays as an unresolved entry of unknown cause.
  Map<String, SignOutAttempt> _attempts(
    Object? value, {
    required Set<String> reserved,
  }) {
    if (value == null) return const {};
    if (value is! List) {
      _note('selection_sign_out_attempts_invalid');
      return {_damagedEntry.attemptId: _damagedEntry};
    }
    final attempts = <String, SignOutAttempt>{};
    // [reserved] holds every fence (the stored ones and the one the recovery marker gives) and grows
    // with every id the file names, the conflicting ones included: nothing made up takes one, or it
    // would stand for a fence.
    // The accounts that two entries of one id, saying different things, name: for these the file
    // has no entry to believe. Which one comes first in the file decides nothing.
    final conflicts = <String, Set<String>>{};
    for (var i = 0; i < value.length; i++) {
      final attempt = SignOutAttempt.fromJson(value[i], position: i);
      if (attempt.cause == null && attempt.accountKey == damagedLedgerAccount) {
        _note('selection_sign_out_attempts_invalid');
      }
      reserved.add(attempt.attemptId);
      final known = attempts[attempt.attemptId];
      if (known == null) {
        attempts[attempt.attemptId] = attempt;
      } else if (known != attempt) {
        (conflicts[attempt.attemptId] ??= {
          known.accountKey,
        }).add(attempt.accountKey);
      }
    }
    if (conflicts.isNotEmpty) _note('selection_sign_out_attempts_invalid');
    // In a fixed order (by id, then account), so that the ids made up do not depend on the order
    // of the file. A name made of the id and the account can come out the same for different pairs
    // (`a-b` and `c`, `a` and `b-c`) or be an id of the file: the next free variant is taken.
    for (final id in conflicts.keys.toList()..sort()) {
      attempts.remove(id);
      for (final account in conflicts[id]!.toList()..sort()) {
        // Unresolved history of unknown cause, one for each account named (every account when one
        // of the entries does not say). It is written back as an entry of its own and settled as
        // other unknown history is: by an acknowledgement, never by the order of the file.
        var name = 'conflict-$id-$account';
        for (var n = 2; reserved.contains(name); n++) {
          name = 'conflict-$id-$account#$n';
        }
        reserved.add(name);
        attempts[name] = SignOutAttempt(
          attemptId: name,
          accountKey: account,
          server: '',
        );
      }
    }
    return attempts;
  }

  static const _damagedEntry = SignOutAttempt(
    attemptId: 'damaged-ledger',
    accountKey: damagedLedgerAccount,
    server: '',
  );

  Set<String> _suppressed(Object? value) {
    if (value == null) return const {};
    if (value is! List) {
      _note('selection_suppressed_invalid');
      return const {};
    }
    final keys = <String>{};
    var invalid = false;
    for (final item in value) {
      if (item is String && item.trim().isNotEmpty) {
        keys.add(item);
      } else {
        invalid = true;
      }
    }
    if (invalid) _note('selection_suppressed_invalid');
    return keys;
  }

  Set<String> _accountKeys(Object? value, String code) {
    if (value == null) return const {};
    if (value is! List) {
      _note(code);
      return const {};
    }
    final keys = <String>{};
    var invalid = false;
    for (final item in value) {
      if (item is String && item.trim().isNotEmpty) {
        keys.add(item);
      } else {
        invalid = true;
      }
    }
    if (invalid) _note(code);
    return keys;
  }

  Map<String, String> _signOutFences(Object? value) {
    if (value == null) return {};
    if (value is! Map) {
      _note('selection_sign_out_fence_invalid');
      return {};
    }
    final fences = <String, String>{};
    for (final entry in value.entries) {
      final key = entry.key;
      final attemptId = entry.value;
      if (key is String &&
          key.trim().isNotEmpty &&
          attemptId is String &&
          attemptId.trim().isNotEmpty) {
        fences[key] = attemptId;
      } else {
        _note('selection_sign_out_fence_invalid');
      }
    }
    return fences;
  }

  SignOutRecovery? _recovery(Object? value) {
    if (value == null) return null;
    if (value is! Map<String, dynamic>) {
      _note('selection_sign_out_invalid');
      return null;
    }
    final key = value['accountKey'];
    final server = value['server'];
    if (key is! String ||
        key.trim().isEmpty ||
        server is! String ||
        !isCanonicalOrigin(server)) {
      _note('selection_sign_out_invalid');
      return null;
    }
    final rawStatus = value['status'];
    final status = SignOutRecoveryStatus.values.where(
      (candidate) => candidate.name == rawStatus,
    );
    if (status.isEmpty) {
      _note('selection_sign_out_status_invalid');
      return SignOutRecovery(
        accountKey: key,
        server: server,
        status: SignOutRecoveryStatus.interrupted,
        attemptId: _attemptId(value['attemptId']),
      );
    }
    return SignOutRecovery(
      accountKey: key,
      server: server,
      status: status.first,
      attemptId: _attemptId(value['attemptId']),
    );
  }

  String? _attemptId(Object? value) =>
      value is String && value.isNotEmpty ? value : null;

  String _newAttemptId() {
    final injected = _newId;
    if (injected != null) return injected();
    final random = Random.secure();
    return [
      for (var i = 0; i < 16; i++)
        random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ].join();
  }

  String? _field(Object? value, String code, bool Function(String) valid) {
    if (value == null) {
      return null;
    }
    if (value is String && valid(value)) {
      return value;
    }
    _note(code);
    return null;
  }

  /// Opens [accountKey] from now on and ends any pending server: the person signed in. An empty
  /// key is refused with an [ArgumentError] and nothing is written.
  Future<void> select(String accountKey) {
    if (accountKey.trim().isEmpty) {
      return Future<void>.error(ArgumentError('An account key is needed.'));
    }
    return _change((s) {
      final suppressed = {...s.suppressedAccounts};
      final recovery = s.signOutRecovery;
      if (recovery != null && needsReauthentication(recovery.status)) {
        suppressed.add(recovery.accountKey);
      }
      return Selection(
        account: accountKey,
        suppressedAccounts: suppressed,
        authenticatedAccounts: s.authenticatedAccounts,
        revokedAccounts: s.revokedAccounts,
        signOutFences: s.signOutFences,
        signOutAttempts: s.signOutAttempts,
      );
    });
  }

  /// Selects the account just adopted after a genuine successful sign-in, releasing only that
  /// account's revoked-secret suppression.
  Future<void> selectAfterSignIn(String accountKey) async {
    if (accountKey.trim().isEmpty) {
      return Future<void>.error(ArgumentError('An account key is needed.'));
    }
    final lastReadable = _lastReadable;
    final intentFence = lastReadable?.signOutFences[accountKey];
    final observedRecovery = lastReadable?.signOutRecovery;
    // The authentication failures this sign-in follows: the ones recorded before it, never one
    // that began after. A sign-in that read nothing observed none, so it releases none.
    final observedFailures = lastReadable == null
        ? const <String>{}
        : _failuresOf(lastReadable.signOutAttempts, accountKey);
    var pendingReleaseNeeded = false;
    await _change(
      (s) {
        if (!_authenticationReleaseIsCurrent(
          accountKey,
          intentFence,
          observedRecovery,
          s,
        )) {
          pendingReleaseNeeded = false;
          return Selection(
            account: s.account,
            pendingServer: s.pendingServer,
            signOutRecovery: s.signOutRecovery,
            suppressedAccounts: s.suppressedAccounts,
            authenticatedAccounts: s.authenticatedAccounts,
            revokedAccounts: s.revokedAccounts,
            signOutFences: s.signOutFences,
            signOutAttempts: _released(
              s.signOutAttempts,
              accountKey,
              observedFailures,
            ),
          );
        }
        final suppressed = {...s.suppressedAccounts};
        final recovery = s.signOutRecovery;
        final consumesObservedRecovery =
            observedRecovery != null &&
            _sameSignOutAttempt(recovery, observedRecovery);
        if (recovery != null && needsReauthentication(recovery.status)) {
          suppressed.add(recovery.accountKey);
        }
        suppressed.remove(accountKey);
        pendingReleaseNeeded =
            s.suppressedAccounts.contains(accountKey) ||
            s.revokedAccounts.contains(accountKey) ||
            recovery?.accountKey == accountKey;
        final authenticated = {...s.authenticatedAccounts};
        if (pendingReleaseNeeded) {
          authenticated.add(accountKey);
        }
        final revoked = {...s.revokedAccounts}..remove(accountKey);
        return Selection(
          account: accountKey,
          signOutRecovery: consumesObservedRecovery ? null : recovery,
          suppressedAccounts: suppressed,
          authenticatedAccounts: authenticated,
          revokedAccounts: revoked,
          signOutFences: s.signOutFences,
          signOutAttempts: _released(
            s.signOutAttempts,
            accountKey,
            observedFailures,
          ),
        );
      },
      onPersistenceFailure: (latest) {
        // What this sign-in released in the state it read, kept as the ids themselves.
        final failures = _releasing(
          latest.signOutAttempts,
          accountKey,
          observedFailures,
        );
        if (pendingReleaseNeeded || failures.isNotEmpty) {
          _rememberAuthenticationRelease(
            accountKey,
            intentFence,
            observedRecovery,
            failures: failures,
            adopts: pendingReleaseNeeded,
          );
        }
      },
      onReadFailure: () {
        if (lastReadable == null) return;
        final adopts =
            lastReadable.suppressedAccounts.contains(accountKey) ||
            lastReadable.revokedAccounts.contains(accountKey) ||
            lastReadable.signOutRecovery?.accountKey == accountKey;
        final failures = _releasing(
          lastReadable.signOutAttempts,
          accountKey,
          observedFailures,
        );
        if (adopts || failures.isNotEmpty) {
          _rememberAuthenticationRelease(
            accountKey,
            intentFence,
            observedRecovery,
            failures: failures,
            adopts: adopts,
          );
        }
      },
    );
  }

  /// Records a confirmed revocation without overwriting a newer attempt's marker.
  ///
  /// The suppression and confirmed revocation survive even when [attempt] no longer owns the
  /// marker. A successful fresh authentication after that intent exempts the account.
  Future<bool> recordRevokedSignOut(SignOutRecoveryAttempt attempt) =>
      _enqueue(() async {
        final key = attempt.marker.accountKey;
        final (shouldSuppress, contents) = await _withFileLock(() async {
          final current = await _read();
          if (!_loaded) throw const SelectionUnavailable();
          final freshlyAuthenticated = current.authenticatedAccounts.contains(
            key,
          );
          final suppressed = {...current.suppressedAccounts};
          final revoked = {...current.revokedAccounts};
          if (freshlyAuthenticated) {
            suppressed.remove(key);
            revoked.remove(key);
          } else {
            suppressed.add(key);
            revoked.add(key);
          }
          final ownsMarker = _sameSignOutAttempt(
            current.signOutRecovery,
            attempt.marker,
          );
          final next = _withPendingAuthenticationReleases(
            Selection(
              account: current.account,
              pendingServer: current.pendingServer,
              signOutRecovery: ownsMarker
                  ? SignOutRecovery(
                      accountKey: attempt.marker.accountKey,
                      server: attempt.marker.server,
                      status: SignOutRecoveryStatus.revokedSecret,
                      attemptId: attempt.marker.attemptId,
                    )
                  : current.signOutRecovery,
              suppressedAccounts: suppressed,
              authenticatedAccounts: current.authenticatedAccounts,
              revokedAccounts: revoked,
              signOutFences: current.signOutFences,
              signOutAttempts: _ledgerAfter(
                current,
                attempt,
                SignOutAttemptOutcome.partial,
              ),
            ),
            current,
          );
          final shouldSuppress =
              !next.authenticatedAccounts.contains(key) &&
              next.suppressedAccounts.contains(key);
          if (next == current) return (shouldSuppress, null);
          final written = await _persist(next);
          _consumePendingAuthenticationReleases();
          return (shouldSuppress, written);
        });
        if (contents != null) await afterWrite?.call(file, contents);
        return shouldSuppress;
      });

  /// Remembers the server [origin] the person chose to follow, leaving the selected account. A
  /// value that is not a canonical origin is refused with an [ArgumentError] and nothing is
  /// written.
  Future<void> followPending(String origin) {
    if (!isCanonicalOrigin(origin)) {
      return Future<void>.error(ArgumentError('A canonical origin is needed.'));
    }
    return _change(
      (s) => Selection(
        account: s.account,
        pendingServer: origin,
        signOutRecovery: s.signOutRecovery,
        suppressedAccounts: s.suppressedAccounts,
        authenticatedAccounts: s.authenticatedAccounts,
        revokedAccounts: s.revokedAccounts,
        signOutFences: s.signOutFences,
        signOutAttempts: s.signOutAttempts,
      ),
    );
  }

  /// Forgets a pending server, leaving the selected account as it is.
  Future<void> dropPending() => _change(
    (s) => Selection(
      account: s.account,
      signOutRecovery: s.signOutRecovery,
      suppressedAccounts: s.suppressedAccounts,
      authenticatedAccounts: s.authenticatedAccounts,
      revokedAccounts: s.revokedAccounts,
      signOutFences: s.signOutFences,
      signOutAttempts: s.signOutAttempts,
    ),
  );

  /// Persists the chooser before any irreversible sign-out work starts.
  ///
  /// The attempt is recorded in the ledger in this same write, bound to its own ID, [cause] and
  /// account, with the outcome "begun". Nothing else is written to the ledger here.
  Future<SignOutRecoveryAttempt> beginSignOut(
    String accountKey,
    String server, {
    SignOutCause cause = SignOutCause.explicit,
    String? endedSignIn,
  }) async {
    if (accountKey.trim().isEmpty || !isCanonicalOrigin(server)) {
      throw ArgumentError('A valid account and origin are needed.');
    }
    SignOutRecovery? previous;
    final marker = SignOutRecovery(
      accountKey: accountKey,
      server: server,
      attemptId: _newAttemptId(),
    );
    await _change((s) {
      final suppressed = {...s.suppressedAccounts};
      final prior = s.signOutRecovery;
      previous = prior;
      if (prior != null && needsReauthentication(prior.status)) {
        suppressed.add(prior.accountKey);
      }
      final authenticated = {...s.authenticatedAccounts}..remove(accountKey);
      final fences = {...s.signOutFences, accountKey: marker.attemptId!};
      // The fence this attempt overwrites, when an older file left no entry behind it.
      final history = <String, SignOutAttempt>{};
      final legacy = _legacyHistory(s, accountKey);
      if (legacy != null) {
        history[legacy.attemptId] = legacy;
      }
      return Selection(
        account: s.account,
        pendingServer: s.pendingServer,
        suppressedAccounts: suppressed,
        authenticatedAccounts: authenticated,
        revokedAccounts: s.revokedAccounts,
        signOutFences: fences,
        signOutAttempts: _pruned({
          ...s.signOutAttempts,
          ...history,
          marker.attemptId!: SignOutAttempt(
            attemptId: marker.attemptId!,
            accountKey: accountKey,
            server: server,
            cause: cause,
            endedSignIn: endedSignIn,
          ),
        }, fences),
        signOutRecovery: marker,
      );
    }, invalidatesAuthenticationFor: accountKey);
    return SignOutRecoveryAttempt._(
      marker: marker,
      previous: previous,
      cause: cause,
    );
  }

  /// Restores the prior recovery marker only while [attempt]'s marker is still current.
  ///
  /// The latest account, pending server and suppression set are preserved. Returns false when
  /// another selection or recovery update has superseded this attempt. If the write fails, the
  /// attempt marker remains durable and the error is surfaced to the caller.
  Future<bool> rollbackSignOut(SignOutRecoveryAttempt attempt) => _enqueue(
    () async {
      final (restored, written) = await _withFileLock(() async {
        final current = await _read();
        if (!_loaded) throw const SelectionUnavailable();
        // The attempt itself is rolled back whoever owns the marker now: nothing is owed for it.
        // Every other entry (an explicit cleanup still owed, an authentication failure) stays
        // exactly as it is, except for the releases this write takes over: the ledger written is
        // the one they produced, never the one read before them.
        final effective = _withPendingAuthenticationReleases(current, current);
        final ledger = _ledgerAfter(
          effective,
          attempt,
          SignOutAttemptOutcome.rolledBack,
        );
        final owns = current.signOutRecovery == attempt.marker;
        final next = Selection(
          account: effective.account,
          pendingServer: effective.pendingServer,
          signOutRecovery: owns
              ? _restoredMarker(attempt.previous, effective)
              : effective.signOutRecovery,
          suppressedAccounts: effective.suppressedAccounts,
          authenticatedAccounts: effective.authenticatedAccounts,
          revokedAccounts: effective.revokedAccounts,
          signOutFences: effective.signOutFences,
          signOutAttempts: ledger,
        );
        if (!owns && next == current) return (false, null);
        final contents = await _persist(next);
        _consumePendingAuthenticationReleases();
        return (owns, contents);
      });
      if (written != null) await afterWrite?.call(file, written);
      return restored;
    },
  );

  SignOutRecovery? _restoredMarker(
    SignOutRecovery? previous,
    Selection current,
  ) {
    if (previous == null) return null;
    if (current.authenticatedAccounts.contains(previous.accountKey)) {
      return null;
    }
    if (!current.revokedAccounts.contains(previous.accountKey)) {
      return previous;
    }
    return SignOutRecovery(
      accountKey: previous.accountKey,
      server: previous.server,
      status: SignOutRecoveryStatus.revokedSecret,
      attemptId: previous.attemptId,
    );
  }

  /// Updates the outcome of [attempt]. The marker changes only while [attempt] still owns it; the
  /// attempt's own ledger entry gets its outcome whoever owns the marker, in the same write.
  ///
  /// [importCleaned] says the import cleanup of an explicit sign-out finished clean (the whole
  /// import folder of the account was removed): it acknowledges that attempt and the earlier
  /// open entries of the account, which that cleanup also settled.
  Future<bool> updateSignOutStatus(
    SignOutRecoveryAttempt attempt,
    SignOutRecoveryStatus status, {
    bool importCleaned = false,
    Set<String> covered = const {},
  }) => _enqueue(() async {
    final (updated, contents) = await _withFileLock(() async {
      final current = await _read();
      if (!_loaded) throw const SelectionUnavailable();
      final owns = _sameSignOutAttempt(current.signOutRecovery, attempt.marker);
      final ledger = _ledgerAfter(
        current,
        attempt,
        _outcomeOf(status),
        importCleaned: importCleaned,
        covered: covered,
      );
      final next = _withPendingAuthenticationReleases(
        Selection(
          account: current.account,
          pendingServer: current.pendingServer,
          suppressedAccounts: current.suppressedAccounts,
          authenticatedAccounts: current.authenticatedAccounts,
          revokedAccounts: current.revokedAccounts,
          signOutFences: current.signOutFences,
          signOutAttempts: ledger,
          signOutRecovery: owns
              ? SignOutRecovery(
                  accountKey: attempt.marker.accountKey,
                  server: attempt.marker.server,
                  status: status,
                  attemptId: attempt.marker.attemptId,
                )
              : current.signOutRecovery,
        ),
        current,
      );
      if (!owns && next == current) return (false, null);
      final written = await _persist(next);
      _consumePendingAuthenticationReleases();
      return (owns, written);
    });
    if (contents != null) await afterWrite?.call(file, contents);
    return updated;
  });

  /// Removes the recovery marker without changing the selected account or pending server.
  Future<void> clearSignOutRecovery() => _change(
    (s) => Selection(
      account: s.account,
      pendingServer: s.pendingServer,
      suppressedAccounts: s.suppressedAccounts,
      authenticatedAccounts: s.authenticatedAccounts,
      revokedAccounts: s.revokedAccounts,
      signOutFences: s.signOutFences,
      signOutAttempts: s.signOutAttempts,
    ),
  );

  /// The ids of the entries nothing has settled yet for [accountKey], read from the file now: what
  /// a cleanup that starts now would cover (the snapshot it hands to [updateSignOutStatus]).
  Future<Set<String>> openEntries(String accountKey) async {
    final s = await load();
    if (!_loaded) throw const SelectionUnavailable();
    return _openIds(s, accountKey);
  }

  // What is open for [accountKey] in [s]: the same answer for [openEntries] and [read]. A file
  // that could not be read as a whole owes the wildcard entry to every account until it is written.
  Set<String> _openIds(Selection s, String accountKey) {
    if (_ledgerDamaged && !s.signOutAttempts.containsKey('damaged-ledger')) {
      return {_damagedEntry.attemptId};
    }
    return {
      for (final a in _attemptsOf(s, accountKey))
        if (a.concerns(accountKey) && !a.resolvedFor(accountKey)) a.attemptId,
    };
  }

  /// The ledger entry of [attemptId] as last read or written; null when there is none.
  SignOutAttempt? attemptOf(String attemptId) =>
      _current.signOutAttempts[attemptId];

  @override
  Future<ImportGateRead> read(
    String accountKey, {
    required bool hasData,
  }) async {
    final s = await load();
    if (!_loaded) throw const SelectionUnavailable();
    return _gateRead(s, accountKey, hasData: hasData);
  }

  ImportGateRead _gateRead(
    Selection s,
    String accountKey, {
    required bool hasData,
  }) {
    if (_ledgerDamaged && !s.signOutAttempts.containsKey('damaged-ledger')) {
      // The file could not be read as a whole: what it owed is unknown, for every account.
      return ImportGateRead(
        hasData ? ImportGate.ambiguous : ImportGate.settle,
        _openIds(s, accountKey),
      );
    }
    final attempts = _attemptsOf(s, accountKey);
    return ImportGateRead(
      evaluateImportGate(accountKey, attempts, hasData: hasData),
      _openIds(s, accountKey),
      endedSignIns: {
        for (final a in attempts)
          if (a.cause == SignOutCause.explicit && a.endedSignIn != null)
            a.endedSignIn!,
      },
    );
  }

  // The entries that speak for [accountKey], plus its history that no entry explains: a fence of
  // an older file with no attempt behind it is an unresolved attempt of unknown cause.
  List<SignOutAttempt> _attemptsOf(Selection s, String accountKey) {
    final attempts = [
      for (final a in s.signOutAttempts.values)
        if (a.concerns(accountKey)) a,
    ];
    if (_legacyHistory(s, accountKey) case final legacy?) attempts.add(legacy);
    return attempts;
  }

  // The history of [accountKey] that no entry explains: the fence of an older file with no attempt
  // behind it. It is the one slot the next attempt overwrites, so that attempt first writes it
  // down as an entry of its own (at most one per account: afterwards an entry explains the fence).
  SignOutAttempt? _legacyHistory(Selection s, String accountKey) {
    final fence = s.signOutFences[accountKey];
    if (fence == null) return null;
    // Explained by an entry of this account (or the wildcard) only, never by another's of that id.
    if (s.signOutAttempts[fence]?.concerns(accountKey) ?? false) return null;
    return SignOutAttempt(
      attemptId: fence,
      accountKey: accountKey,
      server: s.signOutRecovery?.accountKey == accountKey
          ? s.signOutRecovery!.server
          : '',
    );
  }

  @override
  Future<void> acknowledge(String accountKey, Set<String> attemptIds) =>
      _change((s) => _acknowledging(s, accountKey, attemptIds));

  Selection _acknowledging(
    Selection s,
    String accountKey,
    Set<String> attemptIds,
  ) => Selection(
    account: s.account,
    pendingServer: s.pendingServer,
    signOutRecovery: s.signOutRecovery,
    suppressedAccounts: s.suppressedAccounts,
    authenticatedAccounts: s.authenticatedAccounts,
    revokedAccounts: s.revokedAccounts,
    signOutFences: s.signOutFences,
    signOutAttempts: _pruned({
      ...s.signOutAttempts,
      if (_ledgerDamaged) _damagedEntry.attemptId: _damagedEntry,
      for (final a in [
        ..._attemptsOf(s, accountKey),
        if (_ledgerDamaged) _damagedEntry,
      ])
        if (attemptIds.contains(a.attemptId))
          a.attemptId: _resolvedFor(a, accountKey),
    }, s.signOutFences),
  );

  @override
  Future<ImportSettled> settleExactly(
    String accountKey,
    Set<String> shown, {
    required Future<void> Function() detach,
  }) => _enqueue(() async {
    var result = ImportSettled.changed;
    late String contents;
    await _withFileLock(() async {
      final latest = await _read();
      if (!_loaded) throw const SelectionUnavailable();
      final read = _gateRead(latest, accountKey, hasData: true);
      final open = read.attemptIds;
      final holds =
          (read.gate == ImportGate.ambiguous ||
              read.gate == ImportGate.clean) &&
          open.length == shown.length &&
          open.containsAll(shown);
      if (!holds) return;
      try {
        await detach();
      } on Object {
        result = ImportSettled.detachFailed;
        return;
      }
      try {
        contents = await _persist(
          _withPendingAuthenticationReleases(
            _acknowledging(latest, accountKey, shown),
            latest,
          ),
        );
      } on Object {
        result = ImportSettled.acknowledgeFailed;
        return;
      }
      _consumePendingAuthenticationReleases();
      result = ImportSettled.settled;
    });
    if (result == ImportSettled.settled) await afterWrite?.call(file, contents);
    return result;
  });

  /// Drops what nothing is owed for any more, except the entry a fence still points at (the
  /// latest attempt of an account), so that history cannot be mistaken for an older file's.
  Map<String, SignOutAttempt> _pruned(
    Map<String, SignOutAttempt> attempts,
    Map<String, String> fences,
  ) {
    final kept = fences.values.toSet();
    return {
      for (final e in attempts.entries)
        if (kept.contains(e.key) || !e.value.resolvedFor(e.value.accountKey))
          e.key: e.value,
    };
  }

  // The ids of the account's authentication failures that are not yet released.
  Set<String> _failuresOf(Map<String, SignOutAttempt> attempts, String key) => {
    for (final a in attempts.values)
      if (a.accountKey == key &&
          a.cause == SignOutCause.authFailure &&
          !a.resolvedFor(key))
        a.attemptId,
  };

  // The failures a sign-in of [accountKey] releases: the open ones it observed ([observed]).
  Set<String> _releasing(
    Map<String, SignOutAttempt> attempts,
    String accountKey,
    Set<String> observed,
  ) => _failuresOf(attempts, accountKey).intersection(observed);

  /// A genuine new sign-in of [accountKey] releases the authentication failures it follows
  /// ([observed]) and nothing else: an explicit cleanup stays owed.
  Map<String, SignOutAttempt> _released(
    Map<String, SignOutAttempt> attempts,
    String accountKey,
    Set<String> observed,
  ) {
    final releasing = _releasing(attempts, accountKey, observed);
    if (releasing.isEmpty) return attempts;
    return {
      for (final e in attempts.entries)
        e.key: releasing.contains(e.key)
            ? e.value.copyWith(acknowledged: true)
            : e.value,
    };
  }

  SignOutAttempt _resolvedFor(SignOutAttempt a, String accountKey) =>
      a.accountKey == damagedLedgerAccount
      ? a.copyWith(
          acknowledgedAccounts: {...a.acknowledgedAccounts, accountKey},
        )
      : a.copyWith(acknowledged: true);

  /// The ledger after [attempt] ended as [outcome]: its own entry only, except that a clean
  /// import cleanup of an explicit one ([importCleaned]) also settles the account's earlier open
  /// entries (it removed the whole import folder, after every one of them was recorded).
  Map<String, SignOutAttempt> _ledgerAfter(
    Selection s,
    SignOutRecoveryAttempt attempt,
    SignOutAttemptOutcome outcome, {
    bool importCleaned = false,
    Set<String> covered = const {},
  }) {
    final key = attempt.marker.accountKey;
    final attempts = {...s.signOutAttempts};
    // An attempt the ledger no longer holds and the account's fence no longer points at was
    // settled and pruned while a newer one began: a late write of it brings nothing back. (Bounded:
    // it needs no record of what was pruned, only the entries and the fence that exist now.)
    if (!attempts.containsKey(attempt.attemptId) &&
        s.signOutFences[key] != attempt.attemptId) {
      return _pruned(attempts, s.signOutFences);
    }
    // A rollback only undoes an attempt that recorded nothing: a recorded outcome (the server
    // revoked it, the secret is gone) is never turned back into "nothing happened".
    final recorded = attempts[attempt.attemptId];
    if (outcome == SignOutAttemptOutcome.rolledBack &&
        recorded != null &&
        recorded.outcome != SignOutAttemptOutcome.begun) {
      return _pruned(attempts, s.signOutFences);
    }
    attempts[attempt.attemptId] =
        (attempts[attempt.attemptId] ??
                SignOutAttempt(
                  attemptId: attempt.attemptId,
                  accountKey: key,
                  server: attempt.marker.server,
                  cause: attempt.cause,
                ))
            .copyWith(outcome: outcome);
    if (importCleaned && attempt.cause == SignOutCause.explicit) {
      // Exactly what the cleanup covered: this attempt and the entries its hook listed when the
      // cleanup began (its snapshot, [covered]). Nothing is inferred from the order of the
      // entries, which the file keeps by id and not by time. An attempt that began after the
      // snapshot, whatever it is, was not covered and stays exactly as it is. The state [s] is
      // the one read under the file lock.
      final known = {for (final a in _attemptsOf(s, key)) a.attemptId: a};
      for (final id in {attempt.attemptId, ...covered}) {
        final a = attempts[id] ?? known[id];
        if (a != null && a.concerns(key) && !a.resolvedFor(key)) {
          attempts[id] = _resolvedFor(a, key);
        }
      }
    }
    return _pruned(attempts, s.signOutFences);
  }

  SignOutAttemptOutcome _outcomeOf(SignOutRecoveryStatus status) =>
      switch (status) {
        SignOutRecoveryStatus.completed ||
        SignOutRecoveryStatus.revocationUnconfirmed ||
        SignOutRecoveryStatus.record ||
        SignOutRecoveryStatus.cache => SignOutAttemptOutcome.completed,
        SignOutRecoveryStatus.pending => SignOutAttemptOutcome.begun,
        SignOutRecoveryStatus.secret ||
        SignOutRecoveryStatus.revokedSecret ||
        SignOutRecoveryStatus.interrupted => SignOutAttemptOutcome.partial,
      };

  /// Applies [transform] to the state when its turn comes, loading the file first when it has not
  /// been read yet, and writes the result.
  Future<void> _change(
    Selection Function(Selection latest) transform, {
    String? invalidatesAuthenticationFor,
    void Function(Selection latest)? onPersistenceFailure,
    void Function()? onReadFailure,
  }) {
    return _enqueue(() async {
      late String contents;
      await _withFileLock(onLockFailure: onReadFailure, () async {
        final latest = await _read();
        if (!_loaded) {
          onReadFailure?.call();
          throw const SelectionUnavailable();
        }
        final next = _withPendingAuthenticationReleases(
          transform(latest),
          latest,
          invalidatesAuthenticationFor,
        );
        try {
          contents = await _persist(next);
        } on Object {
          onPersistenceFailure?.call(latest);
          rethrow;
        }
        _consumePendingAuthenticationReleases();
      });
      await afterWrite?.call(file, contents);
    });
  }

  Selection _withPendingAuthenticationReleases(
    Selection selection,
    Selection latest, [
    String? invalidatesAuthenticationFor,
  ]) {
    final pending = _pendingAuthenticationReleases[file.absolute.path];
    if (pending == null || pending.isEmpty) return selection;
    final suppressed = {...selection.suppressedAccounts};
    final authenticated = {...selection.authenticatedAccounts};
    final revoked = {...selection.revokedAccounts};
    var recovery = selection.signOutRecovery;
    var attempts = selection.signOutAttempts;
    for (final entry in pending.values.expand((candidates) => candidates)) {
      final key = entry.accountKey;
      // The failures the sign-in observed, by their ids and only those: a failure of the account
      // that began after it, an explicit cleanup and every other account stay as they are. This
      // waits for neither the fence nor the attempt that is beginning: the ids are the evidence
      // that the sign-in followed them.
      attempts = _released(attempts, key, entry.observedFailures);
      // Adopting the account and lifting its suppression is another matter: an attempt that
      // begins for the account blocks it, and the sign-in is no longer the latest word.
      if (key == invalidatesAuthenticationFor ||
          !entry.adopts ||
          !_releaseIsCurrent(entry, latest)) {
        continue;
      }
      suppressed.remove(key);
      authenticated.add(key);
      revoked.remove(key);
      if (recovery?.accountKey == key &&
          entry.observedRecovery != null &&
          _sameSignOutAttempt(recovery, entry.observedRecovery)) {
        recovery = null;
      }
    }
    return Selection(
      account: selection.account,
      pendingServer: selection.pendingServer,
      signOutRecovery: recovery,
      suppressedAccounts: suppressed,
      authenticatedAccounts: authenticated,
      revokedAccounts: revoked,
      signOutFences: selection.signOutFences,
      signOutAttempts: attempts,
    );
  }

  void _rememberAuthenticationRelease(
    String accountKey,
    String? intentFence,
    SignOutRecovery? observedRecovery, {
    Set<String> failures = const {},
    bool adopts = true,
  }) {
    final path = file.absolute.path;
    final candidates =
        ((_pendingAuthenticationReleases[path] ??= {})[accountKey] ??= []);
    final same = candidates.indexWhere(
      (candidate) =>
          candidate.intentFence == intentFence &&
          _sameSignOutAttempt(candidate.observedRecovery, observedRecovery),
    );
    if (same >= 0) {
      // The same sign-in seen again: what it observed is kept, nothing it did not observe is added.
      final known = candidates[same];
      candidates[same] = _PendingAuthenticationRelease(
        accountKey,
        intentFence,
        observedRecovery,
        observedFailures: {...known.observedFailures, ...failures},
        adopts: known.adopts || adopts,
      );
      return;
    }
    candidates.add(
      _PendingAuthenticationRelease(
        accountKey,
        intentFence,
        observedRecovery,
        observedFailures: failures,
        adopts: adopts,
      ),
    );
  }

  void _consumePendingAuthenticationReleases() {
    final path = file.absolute.path;
    _pendingAuthenticationReleases.remove(path);
  }

  bool _releaseIsCurrent(
    _PendingAuthenticationRelease release,
    Selection latest,
  ) {
    final currentFence = latest.signOutFences[release.accountKey];
    if (release.intentFence != null) {
      return currentFence == release.intentFence;
    }
    if (currentFence != null) return false;
    final recovery = latest.signOutRecovery;
    if (recovery?.accountKey == release.accountKey) {
      return release.observedRecovery != null &&
          _sameSignOutAttempt(recovery, release.observedRecovery);
    }
    return true;
  }

  bool _authenticationReleaseIsCurrent(
    String accountKey,
    String? intentFence,
    SignOutRecovery? observedRecovery,
    Selection latest,
  ) => _releaseIsCurrent(
    _PendingAuthenticationRelease(accountKey, intentFence, observedRecovery),
    latest,
  );

  bool _sameSignOutAttempt(SignOutRecovery? first, SignOutRecovery? second) {
    if (first == null || second == null) return first == second;
    if (first.accountKey != second.accountKey ||
        first.server != second.server) {
      return false;
    }
    if (first.attemptId != null && second.attemptId != null) {
      return first.attemptId == second.attemptId;
    }
    // Legacy markers lack a stable ID. Require full equality so an uncertain match cannot
    // release suppression after a status change or same-key replacement.
    return first == second;
  }

  Future<String> _persist(Selection selection) async {
    try {
      // A file that could not be read as a whole leaves its ledger unknown: that is written down
      // (for every account, acknowledged one account at a time) and never forgotten by a write.
      final attempts = {...selection.signOutAttempts};
      var published = selection;
      if (_ledgerDamaged && !attempts.containsKey(_damagedEntry.attemptId)) {
        attempts[_damagedEntry.attemptId] = _damagedEntry;
        published = Selection(
          account: selection.account,
          pendingServer: selection.pendingServer,
          signOutRecovery: selection.signOutRecovery,
          suppressedAccounts: selection.suppressedAccounts,
          authenticatedAccounts: selection.authenticatedAccounts,
          revokedAccounts: selection.revokedAccounts,
          signOutFences: selection.signOutFences,
          signOutAttempts: attempts,
        );
      }
      final contents = <String, Object?>{
        'account': selection.account,
        'pendingServer': selection.pendingServer,
        if (selection.signOutRecovery case final recovery?)
          'signOutRecovery': <String, String>{
            'accountKey': recovery.accountKey,
            'server': recovery.server,
            'status': recovery.status.name,
            if (recovery.attemptId != null) 'attemptId': recovery.attemptId!,
          },
        if (selection.suppressedAccounts.isNotEmpty)
          'suppressedAccounts': selection.suppressedAccounts.toList()..sort(),
        if (selection.authenticatedAccounts.isNotEmpty)
          'authenticatedAccounts': selection.authenticatedAccounts.toList()
            ..sort(),
        if (selection.revokedAccounts.isNotEmpty)
          'revokedAccounts': selection.revokedAccounts.toList()..sort(),
        if (selection.signOutFences.isNotEmpty)
          'signOutFences': {
            for (final key in selection.signOutFences.keys.toList()..sort())
              key: selection.signOutFences[key],
          },
        if (attempts.isNotEmpty)
          'signOutAttempts': [
            for (final id in attempts.keys.toList()..sort())
              attempts[id]!.toJson(),
          ],
      };
      final encoded = jsonEncode(contents);
      await _writeFile(file, encoded);
      // What was written is what is published, for the next read and for [attemptOf] alike.
      _ledgerDamaged = false;
      _lastReadable = _current = published;
      return encoded;
    } on Object {
      throw const SelectionWriteException();
    }
  }

  /// Notes that a stored selection could not be used, once.
  void noteUnusable(String code) => _note(code);
}
