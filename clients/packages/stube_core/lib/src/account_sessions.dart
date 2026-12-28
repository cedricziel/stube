import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;

import 'account_directory.dart';
import 'account_record.dart';
import 'atomic_file.dart';
import 'canonical_origin.dart';
import 'oauth_client.dart';
import 'openid_metadata.dart';
import 'revoke.dart';
import 'secret_store.dart';
import 'server.dart';
import 'sign_out.dart';
import 'step_up.dart';
import 'token_manager.dart';

/// One signed-in account on one server, restored or just adopted.
class AccountSession {
  /// Creates a session.
  const AccountSession({
    required this.record,
    required this.server,
    required this.tokens,
  });

  /// What the app remembers about the account; holds no token.
  final AccountRecord record;

  /// The registry's server the account signed in to.
  final Server server;

  /// The account's refresh token, lock and in-memory access token.
  final TokenManager tokens;
}

/// The outcome of [AccountSessions.adopt].
sealed class AdoptResult {
  const AdoptResult();
}

/// The sign-in was stored and the account is signed in.
final class SessionAdopted extends AdoptResult {
  /// Creates the result for [session].
  const SessionAdopted(this.session, {this.pendingMarkerLeft = false});

  /// The new session.
  final AccountSession session;

  /// Whether the sign-in committed but its pending marker could not be
  /// removed.
  ///
  /// The sign-in has still succeeded: the new token and record are durable.
  /// The leftover marker only makes [AccountSessions.pendingMarker]'s readers
  /// careful: the account reads as unavailable (a sign-in pending) and no
  /// token is revoked after a sign-in, until the next sign-in of this account
  /// commits and clears the marker.
  final bool pendingMarkerLeft;
}

/// The sign-in was refused or could not be stored; nothing was kept.
final class AdoptFailed extends AdoptResult {
  /// Creates the result with its [failure].
  const AdoptFailed(this.failure);

  /// Why nothing was stored.
  final AdoptFailure failure;
}

/// Why [AccountSessions.adopt] kept nothing.
enum AdoptFailure {
  /// The server has no validated OpenID configuration.
  serverNotReady,

  /// The server's issuer is not the origin the account signed in to.
  issuerMismatch,

  /// The server issued no refresh token, so the account could not stay signed
  /// in.
  noRefreshToken,

  /// The ID token's subject is empty.
  invalidAccount,

  /// Another sign-in of this account is in progress.
  accountLocked,

  /// The keystore, the account lock or the account files could not be used
  /// before anything was stored. Nothing changed.
  storageUnavailable,

  /// The tokens could not be saved with the account record; the prior state
  /// was put back.
  accountNotSaved,

  /// Something failed and the prior state could not be put back, or the
  /// session did not match its own account or server. Nothing was cleaned up;
  /// the account reads as having a pending sign-in until a later sign-in
  /// succeeds.
  inconsistent,

  /// The sign-in attempt ended before adoption committed; nothing was kept.
  abandoned,
}

/// Why [AccountSessions.restore] could not restore an account right now.
///
/// Nothing is deleted or changed for any of these: the account's record,
/// folder and refresh token stay as they are, so the account can come back
/// once the cause is gone.
enum UnavailableReason {
  /// The record's server is not in the list given to restore, or has no
  /// validated OpenID configuration.
  serverNotConfigured,

  /// The record cannot be bound to an account (no usable account id).
  recordInvalid,

  /// The server's issuer is not the origin the account signed in to; no
  /// credential was read.
  issuerMismatch,

  /// The server's token endpoint is not on the origin the account signed in
  /// to; no credential was read.
  endpointMismatch,

  /// A sign-in of this account was started and not known to have finished
  /// (`adopt.pending`): the stored token may not belong to the record, so it
  /// was not read or used. The next sign-in that commits clears it.
  pendingAdopt,

  /// Another holder has the account lock.
  accountLocked,

  /// The account lock could not be taken because of an I/O failure.
  lockUnavailable,

  /// The keystore could not be read.
  keystoreUnavailable,

  /// The account file could not be read while checking this account.
  storageUnavailable,
}

/// An account [AccountSessions.restore] kept but could not use right now.
class UnavailableAccount {
  /// Creates the entry.
  const UnavailableAccount(this.record, this.reason);

  /// What the app remembers about the account.
  final AccountRecord record;

  /// Why it is unavailable.
  final UnavailableReason reason;

  @override
  String toString() =>
      'UnavailableAccount(${record.accountKey}, ${reason.name})';
}

/// Whether [AccountSessions.restore] could read the account file.
enum RestoreStorage {
  /// The file was read (a missing file reads as no accounts).
  ok,

  /// Another process holds the account file; nothing was restored.
  busy,

  /// The account file or its lock could not be read; nothing was restored and
  /// nothing was changed.
  unreadable,
}

/// The outcome of [AccountSessions.restore].
class RestoreResult {
  /// Creates a result.
  const RestoreResult({
    this.sessions = const [],
    this.signedOut = const [],
    this.unavailable = const [],
    this.storage = RestoreStorage.ok,
    this.unreadableEntries = 0,
  });

  /// The accounts that are signed in.
  final List<AccountSession> sessions;

  /// Accounts whose refresh token is gone: they have to sign in again. Their
  /// records and folders are kept.
  final List<AccountRecord> signedOut;

  /// Accounts that could not be checked or used, each with why.
  final List<UnavailableAccount> unavailable;

  /// Whether the account file could be read.
  final RestoreStorage storage;

  /// How many stored entries could not be decoded; they stay in the file.
  final int unreadableEntries;
}

/// What signing one account out clears in the app, besides the account's own
/// files: each callback gets the record of the account being signed out.
///
/// An implementation must affect only that account. If the platform cannot
/// separate one account's webview cookies or scheduled work from the others'
/// (a single shared cookie store, a single queue), it must do nothing for that
/// callback rather than clear another account's. They run under the signed-out
/// account's lock, once each; one that throws changes no outcome.
///
/// Because they run with that lock held, a hook must never take or wait for
/// the same account's lock: it must not call [AccountSessions.adopt],
/// [AccountSessions.restore] or [AccountSessions.signOut] for that account, or
/// anything on its `TokenManager`. Those calls cannot succeed until the hook
/// returns. [AccountSessions.adopt], [AccountSessions.restore] and
/// [AccountSessions.signOut] give up after their lock timeouts
/// (`accountLocked`, `AccountSignOutBlocked`) and the sign-out then finishes,
/// but `TokenManager` calls wait for the manager's own lock timeout, 40
/// seconds by default.
class AccountSignOutHooks {
  /// Creates the hooks.
  const AccountSignOutHooks({
    required this.clearWebviewCookies,
    required this.cancelScheduledWork,
  });

  /// Hooks that do nothing.
  const AccountSignOutHooks.none()
    : clearWebviewCookies = _nothing,
      cancelScheduledWork = _nothing;

  /// Clears the webview cookies of [account] only.
  final Future<void> Function(AccountRecord account) clearWebviewCookies;

  /// Cancels the scheduled background work of [account] only.
  final Future<void> Function(AccountRecord account) cancelScheduledWork;

  static Future<void> _nothing(AccountRecord account) async {}
}

/// The outcome of [AccountSessions.signOut].
sealed class SignOutOutcome {
  const SignOutOutcome();
}

/// The account is signed out: its secret, record and session caches are gone.
final class AccountSignedOut extends SignOutOutcome {
  /// Creates the outcome.
  const AccountSignedOut({required this.revoked});

  /// Whether the server confirmed the refresh token's revocation. Signing out
  /// works offline either way.
  final bool revoked;

  @override
  String toString() => 'AccountSignedOut(revoked: $revoked)';
}

/// The account lock could not be taken, so nothing changed.
final class AccountSignOutBlocked extends SignOutOutcome {
  /// Creates the outcome.
  const AccountSignOutBlocked(this.reason);

  /// Why the lock was not taken.
  final SignOutBlock reason;

  @override
  String toString() => 'AccountSignOutBlocked(${reason.name})';
}

/// What a partly failed sign-out left behind.
enum SignOutLeftover {
  /// The refresh token could not be read, or could not be deleted while it was
  /// not revoked (the revocation failed or was skipped): it may still be live
  /// and is still stored, and nothing else was touched. The account stays
  /// signed in; the person can try again.
  secret,

  /// The server confirmed the revocation but the refresh token could not be
  /// deleted: it is dead at the server and still stored here, the session's
  /// access token is forgotten from memory, and nothing else was touched. The next refresh gets `invalid_grant`, which deletes the
  /// secret, calls `onRevoked` and leaves the account signed out.
  revokedSecret,

  /// The secret is gone but the account's record could not be removed; the
  /// next restore lists the account as signed out.
  record,

  /// The secret and the record are gone but the session caches could not all
  /// be deleted.
  cache,
}

/// A sign-out that failed partway. Durable data and unknown files were not
/// touched, and nothing else was tried.
final class AccountSignOutPartial extends SignOutOutcome {
  /// Creates the outcome.
  const AccountSignOutPartial(this.leftover);

  /// What is left to clean up.
  final SignOutLeftover leftover;

  @override
  String toString() => 'AccountSignOutPartial(${leftover.name})';
}

/// The signed-in accounts of one app: adopting a sign-in.
///
/// Secrets live in the [SecretStore] only; this class keeps everything else in
/// `base`, which the caller passes in and which must be app-private and
/// excluded from device backups: `accounts.json` (the [AccountRecord]s),
/// `locks/` and `accounts/<key>/` (one owner-only folder per account).
///
/// Lock order, everywhere: the account lock first, then the accounts-file
/// lock.
class AccountSessions {
  /// Creates the sessions under [base].
  ///
  /// `adoptLockTimeout` is how long a sign-in waits for another holder of the
  /// account lock before it reports [AdoptFailure.accountLocked];
  /// `restoreLockTimeout` is how long [restore] waits for an account's lock
  /// before it reports that account as [UnavailableReason.accountLocked];
  /// `signOutLockTimeout` is how long [signOut] waits for it before it reports
  /// [AccountSignOutBlocked]. [hooks] clear what an explicit sign-out of one
  /// account leaves in the app, for that account only; a failed sign-in never
  /// runs them. [onRevoked] hears of a session the server ended: its refresh
  /// was refused, its secret is deleted, and the record and folder stay so the
  /// app can ask for a new sign-in; a callback that throws changes nothing.
  /// [deleteTree] replaces how a folder is removed (see [AccountDirectories]).
  AccountSessions({
    required Directory base,
    required this._secrets,
    required this.hooks,
    http.Client? httpClient,
    this._adoptLockTimeout = const Duration(seconds: 5),
    this._restoreLockTimeout = const Duration(seconds: 5),
    Duration storageLockTimeout = const Duration(seconds: 5),
    this._signOutLockTimeout = const Duration(seconds: 5),
    this._onRevoked,
    Future<void> Function(Directory directory)? deleteTree,
  }) : _http = httpClient ?? http.Client(),
       _locks = Directory('${base.path}/locks'),
       _directories = deleteTree == null
           ? AccountDirectories(base)
           : AccountDirectories(base, deleteTree: deleteTree),
       _accounts = FileAccountStorage(
         File('${base.path}/accounts.json'),
         lockTimeout: storageLockTimeout,
       );

  final SecretStore _secrets;

  /// What an explicit sign-out clears besides the account's own data.
  final AccountSignOutHooks hooks;

  final http.Client _http;
  final Duration _adoptLockTimeout;
  final Duration _restoreLockTimeout;
  final Duration _signOutLockTimeout;
  final void Function(AccountRecord)? _onRevoked;
  final Directory _locks;
  final AccountDirectories _directories;

  /// Private durable storage for a signed-in account on its server.
  Directory durableFor(AccountSession session) =>
      _directories.durableFor(session.server.origin, session.record.accountId);
  final FileAccountStorage _accounts;
  final _retiring = <Future<void>>[];

  /// Completes when the best-effort revocations of replaced refresh tokens
  /// that are in flight have finished.
  Future<void> settled() => Future.wait(List.of(_retiring));

  /// The file in an account's folder that says a sign-in was started and not
  /// finished, for as long as it is not known to have committed or rolled back.
  static const pendingMarker = 'adopt.pending';

  /// Stores a finished sign-in against [server].
  ///
  /// Refused, with nothing written, when [server] has no validated
  /// configuration or its issuer is not its origin, or when the token set
  /// cannot be adopted. Otherwise the whole sign-in is one critical section
  /// under the account lock: a journal marker, the new refresh token, the
  /// account's folder and its record (which takes the accounts-file lock), and
  /// the lock is held throughout. When any of it fails the prior refresh token
  /// is written back and the prior record, folder and session are left alone;
  /// no hook runs and nothing is signed out. When even that fails the result is
  /// [AdoptFailure.inconsistent] and the journal marker stays.
  ///
  /// After the new state is durable, and only when no pending marker existed
  /// when the sign-in began, the previous refresh token is revoked at the
  /// server's advertised `revocation_endpoint`, but only when that endpoint is
  /// on the server's own origin and the previous session id is known and
  /// differs from the new one (revoking a token also ends its session, which
  /// a re-sign-in in the same browser session shares). A failed revocation
  /// changes nothing locally. When [isCurrent] is supplied, adoption checks
  /// that the owning attempt remains current before writes and rolls back if
  /// it ends before the account commit completes. [onCommitAccepted] is
  /// notified at the irrevocable commit boundary, before journal cleanup.
  Future<AdoptResult> adopt(
    Server server,
    SignInSucceeded result, {
    bool Function()? isCurrent,
    FutureOr<void> Function()? onCommitAccepted,
  }) async {
    bool current() => isCurrent?.call() ?? true;

    if (!current()) return const AdoptFailed(AdoptFailure.abandoned);
    final metadata = server.metadata;
    if (metadata == null) {
      return const AdoptFailed(AdoptFailure.serverNotReady);
    }
    final origin = canonicalOrigin(server.origin);
    if (canonicalOrigin(metadata.issuer) != origin) {
      return const AdoptFailed(AdoptFailure.issuerMismatch);
    }
    final account = result.account;
    final record = AccountRecord.fromSignedIn(origin, account);
    final directory = _directories.directoryFor(origin, account.subject);
    var createdDirectory = false;
    var earlierMarker = false;
    var began = false;
    var markerLeft = false;
    var tokenCommitAccepted = false;
    AccountRecord? previous;
    late final TokenManager tokens;
    String? priorToken;
    try {
      tokens = _manager(
        origin,
        account.subject,
        metadata.tokenEndpoint,
        record: record,
      );
      priorToken = await tokens.adoptWith(
        result.tokens,
        account,
        server: origin,
        lockTimeout: _adoptLockTimeout,
        steps: AdoptSteps(
          begin: () async {
            createdDirectory = !await directory.exists();
            await _directories.create(origin, account.subject);
            earlierMarker =
                await FileSystemEntity.type(
                  '${directory.path}/$pendingMarker',
                ) !=
                FileSystemEntityType.notFound;
            await writeFileAtomically(
              File('${directory.path}/$pendingMarker'),
              jsonEncode({
                'account_key': record.accountKey,
                'started_at': DateTime.now().toUtc().toIso8601String(),
              }),
            );
            began = true;
          },
          commit: () async => previous = await _accounts.upsert(record),
          rollback: () async {
            final before = previous;
            if (before == null) {
              await _accounts.remove(record.accountKey);
            } else {
              await _accounts.upsert(before);
            }
          },
          end: (committed) async {
            if (committed || !earlierMarker) {
              // A marker an earlier sign-in left says the stored token and
              // record may disagree; rolling back to that state does not
              // settle it, only a commit does.
              try {
                await File('${directory.path}/$pendingMarker').delete();
              } on Object {
                // Conservative: it reads as a sign-in still pending. After a
                // commit the caller is told.
                markerLeft = committed;
              }
            }
            if (!committed && createdDirectory) {
              await directory.delete();
            }
          },
        ),
        isCurrent: current,
        onCommitAccepted: () async {
          tokenCommitAccepted = true;
          await onCommitAccepted?.call();
        },
      );
    } on AdoptRefused catch (refused) {
      if (tokenCommitAccepted) {
        // TokenManager calls the acceptance hook only after the account record
        // and secret are committed. A later cleanup or lock-release error
        // cannot undo that state or leave the caller without its live session.
        markerLeft = true;
      } else {
        return AdoptFailed(switch (refused.problem) {
          AdoptProblem.noRefreshToken => AdoptFailure.noRefreshToken,
          AdoptProblem.invalidAccount => AdoptFailure.invalidAccount,
          AdoptProblem.accountLocked => AdoptFailure.accountLocked,
          AdoptProblem.lockUnavailable || AdoptProblem.secretStoreUnavailable =>
            AdoptFailure.storageUnavailable,
          AdoptProblem.abandoned => AdoptFailure.abandoned,
          _ => AdoptFailure.inconsistent,
        });
      }
    } on Object {
      if (tokenCommitAccepted) {
        markerLeft = true;
      } else {
        // Before the journal exists nothing was written: not a half-saved
        // sign-in, just storage that cannot be used.
        return AdoptFailed(
          began
              ? AdoptFailure.accountNotSaved
              : AdoptFailure.storageUnavailable,
        );
      }
    }
    final session = AccountSession(
      record: record,
      server: server,
      tokens: tokens,
    );
    if (!earlierMarker) {
      // With a journal left by an earlier sign-in the stored token's session
      // is unknown: it may be the very session being signed into, and revoking
      // it would end that session. Only a clean prior state retires a token.
      final retiring = _retire(priorToken, previous, record, metadata, origin);
      _retiring.add(retiring);
      unawaited(retiring.whenComplete(() => _retiring.remove(retiring)));
    }
    return SessionAdopted(session, pendingMarkerLeft: markerLeft);
  }

  /// The accounts of a previous run, for the app start.
  ///
  /// Reads only. It never deletes or rewrites a record, a folder or a secret,
  /// and nothing is inferred from a record without a secret, a secret without
  /// a record, or an unreadable file: those are reported, and kept for when the
  /// cause is gone. A lock is removed only when its owner is proven dead
  /// ([TokenManager.recoverLock], [FileAccountStorage.recoverLock]).
  ///
  /// Each account is checked, in this order, before any credential is read:
  /// its server must be in [servers] with a validated configuration, the
  /// configuration's issuer and token endpoint must be on the origin the
  /// account signed in to, and no sign-in of it may be pending. A mismatch
  /// leaves the account in [RestoreResult.unavailable]. The accounts file is
  /// read first and its lock released; then each account's lock is taken
  /// briefly (never the file lock before the account lock), the marker and the
  /// refresh token's presence are checked and the record is read again under
  /// it, so a sign-in in progress is waited for and its token is never seen
  /// without its record. A missing token is [RestoreResult.signedOut].
  Future<RestoreResult> restore(List<Server> servers) async {
    try {
      await _accounts.recoverLock();
    } on Object {
      // Recovery is only ever a convenience; reading reports the failure.
    }
    final AccountLoad load;
    try {
      load = await _accounts.loadResult();
    } on AccountStorageBusy {
      return const RestoreResult(storage: RestoreStorage.busy);
    } on AccountStorageReadError {
      return const RestoreResult(storage: RestoreStorage.unreadable);
    }
    final sessions = <AccountSession>[];
    final signedOut = <AccountRecord>[];
    final unavailable = <UnavailableAccount>[];
    for (final record in load.records) {
      final outcome = await _restoreOne(record, servers);
      switch (outcome) {
        case AccountSession():
          sessions.add(outcome);
        case final UnavailableAccount account:
          unavailable.add(account);
        case final AccountRecord gone:
          signedOut.add(gone);
        case null:
          break;
      }
    }
    return RestoreResult(
      sessions: sessions,
      signedOut: signedOut,
      unavailable: unavailable,
      unreadableEntries: load.unreadable,
    );
  }

  /// Rechecks one saved account after another asynchronous operation.
  ///
  /// Unlike [restore], this reads the current record for [accountKey] and
  /// checks it last, so a caller can validate a selected account immediately
  /// before acting on it without waiting for unrelated accounts afterward.
  /// It uses the same server, pending-marker, account-lock, token-presence,
  /// and fresh-record checks as [restore]. An accounts-file lock during either
  /// read is [RestoreStorage.busy] here; [restore] continues to report a busy
  /// account-file reread as per-account storage unavailable.
  Future<RestoreResult> restoreAccount(
    String accountKey,
    List<Server> servers,
  ) async {
    try {
      await _accounts.recoverLock();
    } on Object {
      // Recovery is only ever a convenience; reading reports the failure.
    }
    final AccountLoad load;
    try {
      load = await _accounts.loadResult();
    } on AccountStorageBusy {
      return const RestoreResult(storage: RestoreStorage.busy);
    } on AccountStorageReadError {
      return const RestoreResult(storage: RestoreStorage.unreadable);
    }
    AccountRecord? record;
    for (final candidate in load.records) {
      if (candidate.accountKey == accountKey) {
        record = candidate;
        break;
      }
    }
    if (record == null) {
      return RestoreResult(unreadableEntries: load.unreadable);
    }
    final Object? outcome;
    try {
      outcome = await _restoreOne(record, servers, propagateAccountsBusy: true);
    } on AccountStorageBusy {
      return RestoreResult(
        storage: RestoreStorage.busy,
        unreadableEntries: load.unreadable,
      );
    }
    return switch (outcome) {
      AccountSession session => RestoreResult(
        sessions: [session],
        unreadableEntries: load.unreadable,
      ),
      UnavailableAccount account => RestoreResult(
        unavailable: [account],
        unreadableEntries: load.unreadable,
      ),
      AccountRecord signedOut => RestoreResult(
        signedOut: [signedOut],
        unreadableEntries: load.unreadable,
      ),
      null => RestoreResult(unreadableEntries: load.unreadable),
      _ => RestoreResult(unreadableEntries: load.unreadable),
    };
  }

  /// An [AccountSession], an [UnavailableAccount], an [AccountRecord] for a
  /// signed-out account, or null when the record went away meanwhile.
  Future<Object?> _restoreOne(
    AccountRecord record,
    List<Server> servers, {
    bool propagateAccountsBusy = false,
  }) async {
    UnavailableAccount unusable(UnavailableReason reason) =>
        UnavailableAccount(record, reason);
    final server = _serverOf(record, servers);
    final metadata = server?.metadata;
    if (server == null || metadata == null) {
      return unusable(UnavailableReason.serverNotConfigured);
    }
    final origin = canonicalOrigin(server.origin);
    if (canonicalOrigin(metadata.issuer) != origin) {
      return unusable(UnavailableReason.issuerMismatch);
    }
    if (canonicalOrigin(metadata.tokenEndpoint) != origin) {
      return unusable(UnavailableReason.endpointMismatch);
    }
    final TokenManager tokens;
    try {
      tokens = _manager(
        origin,
        record.accountId,
        metadata.tokenEndpoint,
        record: record,
      );
    } on AdoptRefused {
      return unusable(UnavailableReason.recordInvalid);
    }
    try {
      await tokens.recoverLock();
    } on Object {
      // The presence check below reports a lock that cannot be used.
    }
    final marker =
        '${_directories.directoryFor(origin, record.accountId).path}'
        '/$pendingMarker';
    AccountRecord? fresh;
    final TokenPresence presence;
    try {
      presence = await tokens.presence(
        lockTimeout: _restoreLockTimeout,
        pending: () async =>
            await FileSystemEntity.type(marker) !=
            FileSystemEntityType.notFound,
        whileLocked: () async {
          for (final stored in await _accounts.load()) {
            if (stored.accountKey == record.accountKey) {
              fresh = stored;
            }
          }
        },
      );
    } on AccountStorageBusy {
      if (propagateAccountsBusy) rethrow;
      return unusable(UnavailableReason.storageUnavailable);
    } on Object {
      return unusable(UnavailableReason.storageUnavailable);
    }
    switch (presence) {
      case TokenPresence.pendingAdopt:
        return unusable(UnavailableReason.pendingAdopt);
      case TokenPresence.locked:
        return unusable(UnavailableReason.accountLocked);
      case TokenPresence.lockUnavailable:
        return unusable(UnavailableReason.lockUnavailable);
      case TokenPresence.keystoreUnavailable:
        return unusable(UnavailableReason.keystoreUnavailable);
      case TokenPresence.absent:
        return fresh;
      case TokenPresence.stored:
        final current = fresh;
        return current == null
            ? null
            : AccountSession(record: current, server: server, tokens: tokens);
    }
  }

  static Server? _serverOf(AccountRecord record, List<Server> servers) {
    final origin = canonicalOrigin(record.server);
    for (final server in servers) {
      if (canonicalOrigin(server.origin) == origin) {
        return server;
      }
    }
    return null;
  }

  TokenManager _manager(
    Uri origin,
    String accountId,
    Uri tokenEndpoint, {
    AccountRecord? record,
  }) => TokenManager.forAccount(
    server: origin,
    accountId: accountId,
    secrets: _secrets,
    tokenEndpoint: tokenEndpoint,
    clientId: appClientId,
    lockDirectory: _locks,
    httpClient: _http,
    onSignedOut: record == null || _onRevoked == null
        ? null
        : () => _onRevoked(record),
  );

  /// Asks for a fresh sign-in of [session]'s account through [browser], for one action.
  StepUp stepUp(
    AccountSession session, {
    required OAuthApp app,
    required BrowserAuthenticator browser,
  }) => StepUp(
    session: session,
    app: app,
    browser: browser,
    secrets: _secrets,
    httpClient: _http,
  );

  /// Ends the fresh sign-ins that a [StepUp] left behind on any of [servers], signed in there or
  /// not. For the app start, which must not wait for it. What cannot be ended now is kept for the
  /// next call.
  Future<void> endStepUpLeftovers(List<Server> servers) => Future.wait([
    for (final server in servers) endStepUpLeftover(_secrets, _http, server),
  ]);

  /// Signs [session]'s account out, once the person confirmed it.
  ///
  /// Under the account lock, held from before the secret changes until the
  /// cleanup is done: the refresh token is revoked best effort, only at the
  /// server's own revocation endpoint (never one the discovery document names
  /// on another origin, and never when it names none), the secret is deleted,
  /// the account's record is removed (this takes the accounts-file lock), and
  /// its session caches are deleted, and the account's [hooks] run once, still
  /// under the lock. A sign-in of the same account that starts meanwhile waits for the
  /// lock, so the tail of this sign-out cannot erase what it stores or cancel
  /// the work it schedules.
  ///
  /// It deletes nothing else: not the account's folder, its durable data (see
  /// [AccountDirectories.durableFor]), files it does not know, or any other
  /// account's data. When the lock cannot be taken it changes nothing and
  /// reports [AccountSignOutBlocked], with no fallback. When a step fails after
  /// another succeeded it stops, reports [AccountSignOutPartial] with what is
  /// left, and never tries another way to delete it; what is left is safe
  /// ([restore] reads an account without a secret as signed out).
  ///
  /// The [hooks] get this account's record and must affect only it. A failing
  /// hook does not change the outcome, and once the secret is deleted nothing
  /// that fails afterwards turns the outcome into a leftover secret.
  ///
  /// A fresh sign-in that a [StepUp] on this server left behind is ended too, best effort: it
  /// changes no outcome, and [endStepUpLeftovers] tries again later.
  Future<SignOutOutcome> signOut(AccountSession session) async {
    // Together, so an unreachable server is waited for only once.
    final leftover = endStepUpLeftover(_secrets, _http, session.server);
    final outcome = await _signOut(session);
    await leftover;
    return outcome;
  }

  Future<SignOutOutcome> _signOut(AccountSession session) async {
    final origin = canonicalOrigin(session.server.origin);
    final record = session.record;
    SignOutLeftover? leftover;
    var secretDeleted = false;
    SignOutResult? result;
    try {
      result =
          await SignOut(
            tokens: session.tokens,
            revocationEndpoint: trustedRevocationEndpoint(session.server),
            // The real hooks run below, inside the lock.
            hooks: const _NoHooks(),
            httpClient: _http,
          ).signOut(
            lockTimeout: _signOutLockTimeout,
            whileLocked: () async {
              secretDeleted = true;
              try {
                await _accounts.remove(record.accountKey);
                try {
                  await _directories.deleteSessionCache(
                    origin,
                    record.accountId,
                  );
                } on Object {
                  leftover = SignOutLeftover.cache;
                }
              } on Object {
                leftover = SignOutLeftover.record;
              }
              // Inside the lock, so a sign-in that starts next cannot have its new
              // session's work cancelled or its cookies cleared. One failing hook
              // neither stops the other nor changes the outcome.
              for (final hook in [
                hooks.clearWebviewCookies,
                hooks.cancelScheduledWork,
              ]) {
                try {
                  await hook(record);
                } on Object {
                  // Not the outcome of an account that is already signed out.
                }
              }
            },
          );
    } on SignOutSecretFailure catch (failure) {
      return AccountSignOutPartial(
        failure.revoked
            ? SignOutLeftover.revokedSecret
            : SignOutLeftover.secret,
      );
    } on Object {
      // Before the secret was deleted, it could not be read or deleted and
      // nothing after it ran. After it, the step that failed (releasing the
      // lock) cannot undo the sign-out, so the outcome is what was cleaned.
      if (!secretDeleted) {
        return const AccountSignOutPartial(SignOutLeftover.secret);
      }
    }
    final blocked = result?.blocked;
    if (blocked != null) {
      return AccountSignOutBlocked(blocked);
    }
    final left = leftover;
    if (left != null) {
      return AccountSignOutPartial(left);
    }
    return AccountSignedOut(revoked: result?.revoked ?? false);
  }

  /// Revokes the refresh token a sign-in replaced, best effort.
  Future<void> _retire(
    String? prior,
    AccountRecord? previous,
    AccountRecord current,
    OpenIdMetadata metadata,
    Uri origin,
  ) async {
    final endpoint = metadata.revocationEndpoint;
    final oldSession = previous?.sessionId;
    final newSession = current.sessionId;
    if (prior == null ||
        endpoint == null ||
        canonicalOrigin(endpoint) != origin ||
        oldSession == null ||
        newSession == null ||
        oldSession == newSession) {
      return;
    }
    // When it fails the old token expires on the server; nothing changes locally.
    await revokeRefreshToken(_http, endpoint, prior);
  }
}

/// Hooks that do nothing: [AccountSessions.signOut] runs the real ones itself,
/// inside the account lock.
class _NoHooks implements SignOutHooks {
  const _NoHooks();

  @override
  Future<void> clearWebviewCookies() async {}

  @override
  Future<void> cancelScheduledWork() async {}
}
