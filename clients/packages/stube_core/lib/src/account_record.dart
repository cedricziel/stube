import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'atomic_file.dart';
import 'canonical_origin.dart';
import 'file_lock.dart';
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
  });

  /// Records [account], who signed in to [server].
  factory AccountRecord.fromSignedIn(Uri server, SignedInAccount account) =>
      AccountRecord(
        server: canonicalOrigin(server),
        accountId: account.subject,
        household: account.household,
        name: account.name,
        email: account.email,
      );

  /// Restores a persisted record.
  factory AccountRecord.fromJson(Map<String, dynamic> json) => AccountRecord(
    server: Uri.parse(json['server']! as String),
    accountId: json['account_id']! as String,
    household: json['household'] as String?,
    name: json['name'] as String?,
    email: json['email'] as String?,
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

  /// The key this account's secret and lock are stored under.
  String get accountKey => accountKeyFor(server, accountId);

  /// The persisted form of this record.
  Map<String, dynamic> toJson() => {
    'server': server.toString(),
    'account_id': accountId,
    if (household != null) 'household': household,
    if (name != null) 'name': name,
    if (email != null) 'email': email,
  };

  @override
  String toString() => 'AccountRecord($server, $accountId, $household)';
}

/// Another holder kept the account file locked past the timeout.
final class AccountStorageBusy implements Exception {
  /// Creates the error.
  const AccountStorageBusy();

  @override
  String toString() => 'AccountStorageBusy';
}

/// The accounts the person signed in, kept in one JSON file.
///
/// Every change is serialised: an async queue per file orders the calls of one
/// isolate, and a `<file>.lock` file orders isolates and processes, so
/// concurrent upserts and removals never lose one another. Waiting for the
/// lock is bounded by [lockTimeout] and ends in [AccountStorageBusy]. Every
/// write replaces the file atomically. A file that cannot be parsed is moved
/// to `<file>.corrupt-<time>` and reads as no accounts.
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

  File get _lockFile => File('${file.path}.lock');

  /// Removes a lock file a previous process left behind.
  ///
  /// Call it once at app start, before any account change is in flight.
  Future<void> clearLock() => FileLock.clear(_lockFile);

  /// The stored accounts, oldest first; unparseable entries are dropped.
  Future<List<AccountRecord>> load() => _serialised(_read);

  /// Stores [record], replacing the one with the same account key.
  Future<void> upsert(AccountRecord record) => _serialised(() async {
    final records = await _read();
    final index = records.indexWhere((r) => r.accountKey == record.accountKey);
    if (index < 0) {
      records.add(record);
    } else {
      records[index] = record;
    }
    await _write(records);
  });

  /// Forgets the account stored under [accountKey].
  Future<void> remove(String accountKey) => _serialised(() async {
    final records = await _read()
      ..removeWhere((r) => r.accountKey == accountKey);
    await _write(records);
  });

  Future<T> _serialised<T>(Future<T> Function() action) async {
    final previous = _queues[file.path] ?? Future<void>.value();
    final done = Completer<void>();
    final tail = _queues[file.path] = done.future;
    await previous;
    try {
      final FileLock lock;
      try {
        lock = await FileLock.acquire(_lockFile, timeout: lockTimeout);
      } on FileLockTimeout {
        throw const AccountStorageBusy();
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

  Future<List<AccountRecord>> _read() async {
    final String text;
    try {
      text = await file.readAsString();
    } on FileSystemException {
      return [];
    }
    final entries = _entries(text);
    if (entries == null) {
      await _moveAside();
      return [];
    }
    return [for (final entry in entries) ?AccountRecord.tryFromJson(entry)];
  }

  static List<Object?>? _entries(String text) {
    try {
      final decoded = jsonDecode(text);
      final entries = decoded is Map<String, dynamic>
          ? decoded['accounts']
          : null;
      return entries is List<Object?> ? entries : null;
    } on FormatException {
      return null;
    }
  }

  Future<void> _moveAside() async {
    final stamp = _clock().toUtc().millisecondsSinceEpoch;
    try {
      await file.rename('${file.path}.corrupt-$stamp');
    } on FileSystemException {
      // Someone else already moved it.
    }
  }

  Future<void> _write(List<AccountRecord> records) => writeFileAtomically(
    file,
    jsonEncode({
      'accounts': [for (final r in records) r.toJson()],
    }),
  );
}
