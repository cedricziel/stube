import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'atomic_file.dart';
import 'canonical_origin.dart';
import 'lock_file.dart';
import 'oauth_client.dart';

/// The key one account on one server is stored under: its refresh token in the
/// [SecretStore], its lock file, its in-memory session.
///
/// The key carries the canonical origin of [server] and the account, so the
/// same person on two servers, or two people on one server, never share a
/// secret or a lock, and one server spelled two ways is one server.
String accountKeyFor(Uri server, String accountId) => base64Url
    .encode(utf8.encode('${canonicalOrigin(server)}\u0000$accountId'))
    .replaceAll('=', '');

/// What the app remembers about a signed-in account besides its refresh token.
///
/// Holds no token of any kind: the refresh token lives in the keystore and the
/// access token in memory, so this record is safe in an ordinary file.
class AccountRecord {
  /// Creates a record.
  const AccountRecord({
    required this.server,
    required this.accountId,
    this.household,
    this.name,
    this.email,
    this.sessionId,
    this.signInId,
  });

  /// Records [account], who signed in to [server], under a new [signInId].
  factory AccountRecord.fromSignedIn(Uri server, SignedInAccount account) =>
      AccountRecord(
        server: canonicalOrigin(server),
        accountId: account.subject,
        household: account.household,
        name: account.name,
        email: account.email,
        sessionId: account.sessionId.isEmpty ? null : account.sessionId,
        signInId: _newSignInId(),
      );

  /// Restores a persisted record.
  factory AccountRecord.fromJson(Map<String, dynamic> json) => AccountRecord(
    server: Uri.parse(json['server']! as String),
    accountId: json['account_id']! as String,
    household: json['household'] as String?,
    name: json['name'] as String?,
    email: json['email'] as String?,
    sessionId: json['session_id'] as String?,
    signInId: json['sign_in_id'] as String?,
  );

  /// Restores one persisted entry, or null when it cannot be parsed.
  static AccountRecord? tryFromJson(Object? json) {
    if (json is! Map<String, dynamic>) {
      return null;
    }
    try {
      return AccountRecord.fromJson(json);
    } on Object {
      return null;
    }
  }

  /// The server the account signed in to.
  final Uri server;

  /// The account's global ID.
  final String accountId;

  /// The household the account was last bound to, when known.
  final String? household;

  /// The display name, when the `profile` scope was granted.
  final String? name;

  /// The email address, when the `email` scope was granted.
  final String? email;

  /// The server session (`sid`) the account's tokens belong to.
  ///
  /// Not a secret: it cannot mint or refresh a token. It stays on this device,
  /// in the app-private account storage (which must be excluded from backups),
  /// and is never sent anywhere, logged or put in an error. It is read for one
  /// purpose: a re-sign-in revokes the previous refresh token only when that
  /// token's session differs from the new one.
  final String? sessionId;

  /// A random name for this sign-in on this device, new even when the server
  /// reuses [sessionId]; null for a sign-in recorded before it existed.
  ///
  /// It goes with the record at sign-out, so files kept under it that a failed
  /// cleanup left are never read by a later sign-in. It is never sent anywhere.
  final String? signInId;

  static String _newSignInId() {
    final random = Random.secure();
    return List.generate(
      16,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
  }

  /// The key this account's secret and lock are stored under.
  String get accountKey => accountKeyFor(server, accountId);

  /// The persisted form of this record.
  Map<String, dynamic> toJson() => {
    'server': server.toString(),
    'account_id': accountId,
    if (household != null) 'household': household,
    if (name != null) 'name': name,
    if (email != null) 'email': email,
    if (sessionId != null) 'session_id': sessionId,
    if (signInId != null) 'sign_in_id': signInId,
  };

  @override
  String toString() => 'AccountRecord($server, $accountId, $household)';
}

/// Another holder kept the account file locked past the timeout.
final class AccountStorageBusy implements Exception {
  /// Creates the error; [age] is how long the holder has had the lock.
  const AccountStorageBusy({this.age});

  /// How long the holder has had the lock, when known.
  final Duration? age;

  @override
  String toString() => 'AccountStorageBusy(age: $age)';
}

/// The account file exists but could not be read or set aside, or its lock
/// could not be taken because of an I/O failure.
///
/// Nothing was written, and nothing is ever written or deleted in response:
/// the file may still hold accounts the app cannot see right now.
final class AccountStorageReadError implements Exception {
  /// Creates the error for the file at [path] with its [cause].
  const AccountStorageReadError(this.path, this.cause);

  /// The account file.
  final String path;

  /// What failed.
  final Object cause;

  @override
  String toString() => 'AccountStorageReadError($path)';
}

/// What [FileAccountStorage.loadResult] read.
class AccountLoad {
  /// Creates a result.
  const AccountLoad(this.records, {this.unreadable = 0});

  /// The accounts that could be decoded, oldest first.
  final List<AccountRecord> records;

  /// How many stored entries could not be decoded (unknown versions or
  /// damaged); they are kept in the file untouched.
  final int unreadable;

  /// Whether every stored entry was decoded.
  bool get complete => unreadable == 0;
}

/// The accounts the person signed in, kept in one JSON file.
///
/// Every change is serialised: an async queue per file orders the calls of one
/// isolate, and a `<file>.lock` file ([LockFile]) orders isolates and
/// processes, so concurrent upserts and removals never lose one another.
/// Waiting for the lock is bounded by [lockTimeout] and ends in
/// [AccountStorageBusy]. Every write replaces the file atomically.
///
/// The file is never overwritten blindly. A missing file reads as no accounts.
/// A file whose bytes cannot be decoded (invalid UTF-8 or JSON, or the wrong
/// shape) is moved aside byte for byte to `<file>.corrupt-<time>` and verified
/// before it reads as no accounts. Any other read failure is an
/// [AccountStorageReadError] and nothing is written. Entries this version
/// cannot decode, and fields it does not know, are written back verbatim by
/// [upsert] and [remove].
class FileAccountStorage {
  /// Creates storage in [file]; its folder is created on the first write.
  FileAccountStorage(
    this.file, {
    this.lockTimeout = const Duration(seconds: 5),
    DateTime Function()? clock,
  }) : _clock = clock ?? DateTime.now;

  /// The file the records are kept in.
  final File file;

  /// How long a change waits for another holder of the file lock.
  final Duration lockTimeout;

  final DateTime Function() _clock;

  /// The tail of each file's queue, by path, so every instance of one file in
  /// this isolate shares it.
  static final _queues = <String, Future<void>>{};

  static const _known = {
    'server',
    'account_id',
    'household',
    'name',
    'email',
    'session_id',
  };

  File get _lockFile => File('${file.path}.lock');

  /// Removes the file lock when its owner is proven dead; see
  /// [LockFile.recover]. Never clears a lock that may be live.
  Future<LockRecovery> recoverLock() => LockFile.recover(_lockFile);

  /// The stored accounts, oldest first; entries that cannot be decoded are
  /// skipped (see [loadResult] to learn about them).
  Future<List<AccountRecord>> load() async => (await loadResult()).records;

  /// The stored accounts and how many entries could not be decoded.
  Future<AccountLoad> loadResult() => _serialised(() async {
    final entries = await _read();
    return AccountLoad([
      for (final e in entries) ?e.record,
    ], unreadable: entries.where((e) => e.record == null).length);
  });

  /// Stores [record], replacing the one with the same account key, and returns
  /// the record it replaced.
  Future<AccountRecord?> upsert(AccountRecord record) => _serialised(() async {
    final entries = await _read();
    final index = entries.indexWhere(
      (e) => e.record?.accountKey == record.accountKey,
    );
    final previous = index < 0 ? null : entries[index].record;
    final fresh = _Entry(record, {
      for (final MapEntry(:key, :value)
          in (index < 0 ? const <String, Object?>{} : entries[index].raw)
              .entries)
        if (!_known.contains(key)) key: value,
      ...record.toJson(),
    });
    if (index < 0) {
      entries.add(fresh);
    } else {
      entries[index] = fresh;
    }
    await _write(entries);
    return previous;
  });

  /// Forgets the account stored under [accountKey].
  Future<void> remove(String accountKey) => _serialised(() async {
    final entries = await _read()
      ..removeWhere((e) => e.record?.accountKey == accountKey);
    await _write(entries);
  });

  Future<T> _serialised<T>(Future<T> Function() action) async {
    final previous = _queues[file.path] ?? Future<void>.value();
    final done = Completer<void>();
    final tail = _queues[file.path] = done.future;
    await previous;
    try {
      final LockFile lock;
      try {
        lock = await LockFile.acquire(_lockFile, timeout: lockTimeout);
      } on LockFileTimeout catch (timeout) {
        throw AccountStorageBusy(age: timeout.age);
      } on LockFileIOError catch (error) {
        throw AccountStorageReadError(file.path, error.cause);
      }
      try {
        return await action();
      } finally {
        await lock.release();
      }
    } finally {
      done.complete();
      if (identical(_queues[file.path], tail)) {
        unawaited(_queues.remove(file.path));
      }
    }
  }

  Future<List<_Entry>> _read() async {
    final List<int> bytes;
    try {
      bytes = await file.readAsBytes();
    } on PathNotFoundException {
      return [];
    } on FileSystemException catch (error) {
      throw AccountStorageReadError(file.path, error);
    }
    final entries = _decode(bytes);
    if (entries == null) {
      await _quarantine(bytes);
      return [];
    }
    return entries;
  }

  static List<_Entry>? _decode(List<int> bytes) {
    try {
      final decoded = jsonDecode(utf8.decode(bytes));
      final entries = decoded is Map<String, dynamic>
          ? decoded['accounts']
          : null;
      if (entries is! List<Object?>) {
        return null;
      }
      return [
        for (final entry in entries)
          if (AccountRecord.tryFromJson(entry) case final record?)
            _Entry(record, entry! as Map<String, dynamic>)
          else
            _Entry(null, const {}, verbatim: entry),
      ];
    } on FormatException {
      return null;
    }
  }

  /// Moves the unreadable bytes aside and checks the copy, or throws.
  Future<void> _quarantine(List<int> bytes) async {
    final stamp = _clock().toUtc().millisecondsSinceEpoch;
    var aside = File('${file.path}.corrupt-$stamp');
    for (var n = 1; await aside.exists(); n++) {
      aside = File('${file.path}.corrupt-$stamp-$n');
    }
    try {
      await file.rename(aside.path);
      final moved = await aside.readAsBytes();
      if (moved.length != bytes.length ||
          !moved.indexed.every((e) => e.$2 == bytes[e.$1])) {
        throw const FileSystemException('quarantined bytes differ');
      }
    } on FileSystemException catch (error) {
      throw AccountStorageReadError(file.path, error);
    }
  }

  Future<void> _write(List<_Entry> entries) => writeFileAtomically(
    file,
    jsonEncode({
      'accounts': [for (final e in entries) e.json],
    }),
  );
}

/// One stored entry: the decoded record, or the raw value kept as it was.
class _Entry {
  _Entry(this.record, this.raw, {this.verbatim});

  final AccountRecord? record;

  /// The entry's fields, so fields this version does not know survive.
  final Map<String, Object?> raw;

  /// The whole entry when it could not be decoded.
  final Object? verbatim;

  Object? get json => record == null ? verbatim : raw;
}
