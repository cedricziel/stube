import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:stube_core/stube_core.dart';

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
      mapEquals(other.signOutFences, signOutFences);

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
  });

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

class _PendingAuthenticationRelease {
  const _PendingAuthenticationRelease(
    this.accountKey,
    this.intentFence,
    this.observedRecovery,
  );

  final String accountKey;
  final String? intentFence;
  final SignOutRecovery? observedRecovery;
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

/// The selection file in the granted accounts folder.
///
/// It exists only over a granted folder: the app builds it from the grant, so a refused grant
/// never reads or writes it. Every read and every change runs in one queue, in call order, and a
/// change is a function of the state when its turn comes, never of the state when it was asked
/// for. The state in memory changes only after a write succeeded. A file that cannot be used
/// reads as nothing chosen, and each cause is logged once as a code with no path or value in it.
class AccountSelection {
  /// Creates the store over [file]; [log] takes a code and is called once per code. A test passes
  /// [writeFile] to make a write fail or to watch it, and [readFile] to make a read fail.
  AccountSelection(
    this.file, {
    void Function(String code)? log,
    Future<void> Function(File file, String contents)? writeFile,
    Future<String> Function(File file)? readFile,
    this.afterWrite,
  }) : _log = log ?? ((code) => debugPrint('photos.selection:$code')),
       _writeFile = writeFile ?? writeSelectionFile,
       _readFile = readFile ?? ((file) => file.readAsString());

  /// The selection file.
  final File file;

  final void Function(String code) _log;
  final Future<void> Function(File file, String contents) _writeFile;
  final Future<String> Function(File file) _readFile;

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

  /// Serializes transactions by absolute file path across replacement app roots in this
  /// process. The short critical section contains only reread, comparison and durable write;
  /// post-write observers run after it has been released.
  Future<T> _withFileLock<T>(Future<T> Function() run) {
    final path = file.absolute.path;
    final previous = _fileTails[path] ?? Future<void>.value();
    final release = Completer<void>();
    final tail = release.future;
    _fileTails[path] = tail;
    return () async {
      await previous;
      try {
        return await run();
      } finally {
        release.complete();
        if (identical(_fileTails[path], tail)) {
          _fileTails.removeWhere((key, _) => key == path);
        }
      }
    }();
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
      _note('selection_invalid');
      return _lastReadable = _current = Selection.none;
    }
    if (decoded is! Map<String, dynamic>) {
      _note('selection_invalid');
      return _lastReadable = _current = Selection.none;
    }
    final recovery = _recovery(decoded['signOutRecovery']);
    final signOutFences = _signOutFences(decoded['signOutFences']);
    if (recovery?.attemptId case final attemptId?) {
      signOutFences.putIfAbsent(recovery!.accountKey, () => attemptId);
    }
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
    );
  }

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
        );
      },
      onPersistenceFailure: (_) {
        if (pendingReleaseNeeded) {
          _rememberAuthenticationRelease(
            accountKey,
            intentFence,
            observedRecovery,
          );
        }
      },
      onReadFailure: () {
        if (lastReadable != null &&
            (lastReadable.suppressedAccounts.contains(accountKey) ||
                lastReadable.revokedAccounts.contains(accountKey) ||
                lastReadable.signOutRecovery?.accountKey == accountKey)) {
          _rememberAuthenticationRelease(
            accountKey,
            intentFence,
            observedRecovery,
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
            ),
            current,
          );
          final shouldSuppress =
              !next.authenticatedAccounts.contains(key) &&
              next.suppressedAccounts.contains(key);
          if (next == current) return (shouldSuppress, null);
          final written = await _persist(next);
          _current = next;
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
    ),
  );

  /// Persists the chooser before any irreversible sign-out work starts.
  Future<SignOutRecoveryAttempt> beginSignOut(
    String accountKey,
    String server,
  ) async {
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
      return Selection(
        account: s.account,
        pendingServer: s.pendingServer,
        suppressedAccounts: suppressed,
        authenticatedAccounts: authenticated,
        revokedAccounts: s.revokedAccounts,
        signOutFences: {...s.signOutFences, accountKey: marker.attemptId!},
        signOutRecovery: marker,
      );
    }, invalidatesAuthenticationFor: accountKey);
    return SignOutRecoveryAttempt._(marker: marker, previous: previous);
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
        if (current.signOutRecovery != attempt.marker) {
          return (false, null);
        }
        final effective = _withPendingAuthenticationReleases(current, current);
        final next = Selection(
          account: effective.account,
          pendingServer: effective.pendingServer,
          signOutRecovery: _restoredMarker(attempt.previous, effective),
          suppressedAccounts: effective.suppressedAccounts,
          authenticatedAccounts: effective.authenticatedAccounts,
          revokedAccounts: effective.revokedAccounts,
          signOutFences: effective.signOutFences,
        );
        final contents = await _persist(next);
        _current = next;
        _consumePendingAuthenticationReleases();
        return (true, contents);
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

  /// Updates the outcome only while [attempt] still owns the durable marker.
  Future<bool> updateSignOutStatus(
    SignOutRecoveryAttempt attempt,
    SignOutRecoveryStatus status,
  ) => _enqueue(() async {
    final (updated, contents) = await _withFileLock(() async {
      final current = await _read();
      if (!_loaded) throw const SelectionUnavailable();
      if (!_sameSignOutAttempt(current.signOutRecovery, attempt.marker)) {
        return (false, null);
      }
      final next = _withPendingAuthenticationReleases(
        Selection(
          account: current.account,
          pendingServer: current.pendingServer,
          suppressedAccounts: current.suppressedAccounts,
          authenticatedAccounts: current.authenticatedAccounts,
          revokedAccounts: current.revokedAccounts,
          signOutFences: current.signOutFences,
          signOutRecovery: SignOutRecovery(
            accountKey: attempt.marker.accountKey,
            server: attempt.marker.server,
            status: status,
            attemptId: attempt.marker.attemptId,
          ),
        ),
        current,
      );
      final written = await _persist(next);
      _current = next;
      _consumePendingAuthenticationReleases();
      return (true, written);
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
    ),
  );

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
      await _withFileLock(() async {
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
        _current = next;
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
    for (final entry in pending.values.expand((candidates) => candidates)) {
      final key = entry.accountKey;
      if (key == invalidatesAuthenticationFor ||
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
    );
  }

  void _rememberAuthenticationRelease(
    String accountKey,
    String? intentFence,
    SignOutRecovery? observedRecovery,
  ) {
    final path = file.absolute.path;
    final candidates =
        ((_pendingAuthenticationReleases[path] ??= {})[accountKey] ??= []);
    if (candidates.any(
      (candidate) =>
          candidate.intentFence == intentFence &&
          _sameSignOutAttempt(candidate.observedRecovery, observedRecovery),
    )) {
      return;
    }
    candidates.add(
      _PendingAuthenticationRelease(accountKey, intentFence, observedRecovery),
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
      };
      final encoded = jsonEncode(contents);
      await _writeFile(file, encoded);
      _lastReadable = selection;
      return encoded;
    } on Object {
      throw const SelectionWriteException();
    }
  }

  /// Notes that a stored selection could not be used, once.
  void noteUnusable(String code) => _note(code);
}
